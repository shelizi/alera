import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/presentation/choice_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/create_workspace_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/remove_workspace_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_tags_dialog.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// What the sidebar, its context menus and the command palette do with
/// workspaces, including the questions they ask first.
class const WorkspaceCommands({
  required final BuildContext context,
  required final WidgetRef ref,
  required final String runtimeId,
  required final MobileRuntimeClient client,
  required final HostCatalog catalog,
  required final ValueChanged<String> onOpen,
  required final ValueChanged<Uri> onOpenLink,
}) {
  bool get canChange => client.supportsWorkspaceMutations;

  /// Runs one change on the Host and shows what is there afterwards.
  Future<void> _change(Future<void> Function() change) async {
    try {
      await change();
    } on Object catch (error) {
      if (context.mounted) showError(context, error);
    }
    if (context.mounted) ref.invalidate(hostCatalogProvider(runtimeId));
  }

  Future<void> create(ProjectSummary project) async {
    final result = await showDialog<WorkspaceCreationResult>(
      context: context,
      barrierDismissible: false,
      builder: (_) => CreateWorkspaceDialog(
        runtimeId: runtimeId,
        client: client,
        project: project,
        workspaceId: catalog
            .workspacesOf(project.id)
            .where((workspace) => !workspace.isArchived)
            .firstOrNull
            ?.id,
        usedBranches: {
          for (final workspace in catalog.workspacesOf(project.id))
            ?workspace.branch,
        },
      ),
    );
    if (result == null || !context.mounted) return;
    if (result.hasSetupWarnings) {
      showError(
        context,
        result.setupLaunchError ?? 'Some setup steps did not finish.',
      );
    }
    onOpen(result.workspace.id);
  }

  /// Creates a workspace in [active], or asks for the project when that is
  /// none that can have more than one.
  Future<void> createIn(ProjectSummary? active) async {
    if (active != null && active.supportsLinkedWorkspaces) {
      return create(active);
    }
    final projects = [
      for (final project in catalog.projects)
        if (project.supportsLinkedWorkspaces) project,
    ];
    if (projects.length == 1) return create(projects.single);
    final chosen = await showDialog<Choice<ProjectSummary>>(
      context: context,
      builder: (_) => ChoiceDialog(
        title: 'New Workspace',
        choices: [for (final project in projects) .new(project, project.name)],
      ),
    );
    if (chosen != null && context.mounted) await create(chosen.value);
  }

  Future<void> rename(WorkspaceSummary workspace) async {
    final name = await askName(
      context,
      title: 'Rename Workspace',
      current: workspace.name,
    );
    if (name == null || !context.mounted) return;
    await _change(() => client.renameWorkspace(workspace.id, name));
  }

  Future<void> setPinned(WorkspaceSummary workspace, {required bool pinned}) =>
      _change(() => client.setWorkspacePinned(workspace.id, pinned));

  /// Pins or unpins [workspace] with everything nested below it.
  Future<void> setTreePinned(
    WorkspaceSummary workspace, {
    required bool pinned,
  }) {
    final below = workspaceDescendantIds(catalog.workspaces, workspace.id);
    return _change(() async {
      for (final other in catalog.workspaces) {
        final inTree = other.id == workspace.id || below.contains(other.id);
        if (inTree && other.isPinned != pinned) {
          await client.setWorkspacePinned(other.id, pinned);
        }
      }
    });
  }

  Future<void> manageTags(WorkspaceSummary workspace) async {
    await showDialog<void>(
      context: context,
      builder: (_) => WorkspaceTagsDialog(
        client: client,
        workspace: workspace,
        tags: catalog.snapshot?.tags ?? const [],
      ),
    );
    if (context.mounted) ref.invalidate(hostCatalogProvider(runtimeId));
  }

  Future<void> chooseSection(WorkspaceSummary workspace) async {
    final chosen = await showDialog<Choice<String>>(
      context: context,
      builder: (_) => ChoiceDialog(
        title: 'Set Section',
        choices: [
          for (final section in catalog.snapshot?.sections ?? const [])
            .new(section.id, section.name),
          const .new('', 'New Section...'),
        ],
        current: workspace.sectionId,
      ),
    );
    if (chosen == null || !context.mounted) return;
    if (chosen.value != '') {
      return _change(
        () => client.setWorkspaceSection(workspace.id, chosen.value),
      );
    }
    final name = await askName(
      context,
      title: 'New Section',
      current: '',
      action: 'Create',
    );
    if (name == null || !context.mounted) return;
    await _change(() => client.createWorkspaceSection(name, workspace.id));
  }

  Future<void> clearSection(WorkspaceSummary workspace) =>
      _change(() => client.setWorkspaceSection(workspace.id, null));

  Future<void> removeSection(WorkspaceSectionSummary section) async {
    final confirmed = await confirmAction(
      context,
      title: context.tr('Delete {section}?', {'section': section.name}),
      message: 'Its workspaces will be preserved and moved to Others.',
      action: 'Delete Section',
    );
    if (!confirmed || !context.mounted) return;
    await _change(() => client.removeWorkspaceSection(section.id));
  }

  Future<void> chooseParent(WorkspaceSummary workspace) async {
    final taken = workspaceDescendantIds(catalog.workspaces, workspace.id);
    final chosen = await showDialog<Choice<String>>(
      context: context,
      builder: (_) => ChoiceDialog(
        title: 'Set Parent Workspace',
        choices: [
          for (final other in catalog.workspacesOf(workspace.projectId))
            if (other.id != workspace.id && !taken.contains(other.id))
              .new(other.id, other.name, detail: other.branch),
        ],
        current: workspace.parentWorkspaceId,
      ),
    );
    if (chosen == null || !context.mounted) return;
    await _change(() async {
      if (workspace.parentWorkspaceId case final parent?) {
        await client.unlinkWorkspaces(
          parentWorkspaceId: parent,
          childWorkspaceId: workspace.id,
        );
      }
      await client.linkWorkspaces(
        parentWorkspaceId: chosen.value,
        childWorkspaceId: workspace.id,
      );
    });
  }

  Future<void> clearParent(WorkspaceSummary workspace) => _change(
    () => client.unlinkWorkspaces(
      parentWorkspaceId: workspace.parentWorkspaceId!,
      childWorkspaceId: workspace.id,
    ),
  );

  void copyPath(WorkspaceSummary workspace) {
    unawaited(Clipboard.setData(.new(text: workspace.path)));
    ScaffoldMessenger.of(
      context,
    ).showSnackBar(const SnackBar(content: Tr('Copied the workspace path.')));
  }

  Future<void> openRepository(WorkspaceSummary workspace) async {
    try {
      final url = await client.workspaceRepositoryRemoteUrl(workspace.id);
      final link = url == null ? null : Uri.tryParse(url);
      if (link == null || !link.isScheme('https')) {
        throw StateError('This workspace has no repository page.');
      }
      onOpenLink(link);
    } on Object catch (error) {
      if (context.mounted) showError(context, error);
    }
  }

  Future<void> sleep(WorkspaceSummary workspace) => _sleep(
    [workspace],
    title: 'Sleep Workspace?',
    message: context.tr(
      'This stops all terminals of "{workspace}" and the programs running in them. Files and tabs are kept.',
      {'workspace': workspace.name},
    ),
    action: 'Sleep',
  );

  Future<void> sleepProject(ProjectSummary project) {
    final workspaces = catalog.workspacesOf(project.id);
    return _sleep(
      workspaces,
      title: 'Sleep Project?',
      message: context.tr(
        'This stops all terminals of the {count} workspaces in "{project}" and the programs running in them. Files and tabs are kept.',
        {'count': workspaces.length, 'project': project.name},
      ),
      action: 'Sleep All',
    );
  }

  Future<void> _sleep(
    List<WorkspaceSummary> workspaces, {
    required String title,
    required String message,
    required String action,
  }) async {
    final confirmed = await confirmAction(
      context,
      title: title,
      message: message,
      action: action,
    );
    if (!confirmed || !context.mounted) return;
    await _change(() async {
      for (final workspace in workspaces) {
        await client.sleepWorkspace(workspace.id);
      }
    });
  }

  Future<void> archive(WorkspaceSummary workspace) async {
    final confirmed = await confirmAction(
      context,
      title: 'Archive Workspace?',
      message: context.tr(
        'This closes all tabs and terminals of "{workspace}" and moves it to the Archived section. Its files and branch are kept.',
        {'workspace': workspace.name},
      ),
      action: 'Archive',
    );
    if (!confirmed || !context.mounted) return;
    await _change(() => client.archiveWorkspace(workspace.id));
  }

  /// Takes [workspace] out of Archived and opens it.
  Future<void> restore(WorkspaceSummary workspace) async {
    if (!canChange || !client.supportsWorkspaceArchive) return;
    var restored = false;
    await _change(() async {
      await client.restoreWorkspace(workspace.id);
      restored = true;
    });
    if (restored && context.mounted) onOpen(workspace.id);
  }

  /// The Host itself refuses to remove a workspace with uncommitted changes.
  static const _keepsUncommittedWork = 'workspaceRemovalRequiresCleanV1';

  /// Deletes the folder of [workspace], and its branch only when the user
  /// chose that.
  Future<void> remove(WorkspaceSummary workspace) async {
    Future<void> remove() => _changeRemoval(() async {
      if (!client.runtimeCapabilities.contains(_keepsUncommittedWork)) {
        // An older Host deletes them, and does not look into archived ones.
        if (workspace.isArchived) {
          throw StateError(
            'This Host cannot check an archived workspace for uncommitted changes. Restore it before removing it.',
          );
        }
        if (!(await client.loadWorkspaceGitSyncState(workspace.id)).clean) {
          throw StateError(
            'This workspace has uncommitted changes, so it was not removed. Commit or discard them first.',
          );
        }
      }
      await client.removeManagedWorkspace(workspace.id, deleteBranch: false);
    });
    if (catalog.snapshot?.confirmWorkspaceRemoval == false) return remove();
    var children = 0;
    try {
      children = (await client.cascadePreview(workspace.id)).length - 1;
    } on Object {
      // Only used to explain what happens to them.
    }
    if (!context.mounted) return;
    final deleteBranch = await askWorkspaceRemoval(
      context,
      workspace: workspace,
      canDeleteBranch: client.supportsBranchRemoval,
      hasChildren: children > 0,
    );
    if (deleteBranch == null || !context.mounted) return;
    await (deleteBranch ? _removeWithBranch(workspace) : remove());
  }

  Future<void> _removeWithBranch(WorkspaceSummary workspace) async {
    WorkspaceBranchNotMergedException? unmerged;
    Future<void> remove(String? confirmed) async {
      unmerged = null;
      try {
        await client.removeManagedWorkspaceAndBranch(
          workspace.id,
          .new(confirmedUnmergedTip: confirmed),
        );
      } on WorkspaceBranchNotMergedException catch (question) {
        unmerged = question;
      }
    }

    await _changeRemoval(() => remove(null));
    // Asked again when the branch moved on meanwhile.
    while (true) {
      final question = unmerged;
      if (question == null || !context.mounted) return;
      if (!await confirmUnmergedBranch(context, question)) return;
      await _changeRemoval(() => remove(question.tip));
    }
  }

  /// Explains in the language of the user why the Host refused.
  Future<void> _changeRemoval(Future<void> Function() change) => _change(
    () async {
      try {
        await change();
      } on Object catch (error) {
        if (!context.mounted) rethrow;
        throw StateError(workspaceRemovalErrorText(context, errorText(error)));
      }
    },
  );

  List<MenuEntry> menu(WorkspaceSummary workspace) {
    final shared = client.supportsWorkspaceSidebarParity && canChange;
    MenuEntry entry(
      String label,
      IconData icon,
      FutureOr<void> Function() run,
    ) => .new(label: label, icon: icon, onSelected: () => run());
    final sections = shared && client.supportsWorkspaceSections;
    final archives = canChange && client.supportsWorkspaceArchive;
    final hasChildren = workspaceDescendantIds(
      catalog.workspaces,
      workspace.id,
    ).isNotEmpty;
    return [
      if (canChange)
        entry('Rename', LucideIcons.pencil, () => rename(workspace)),
      if (shared) ...[
        workspace.isPinned
            ? entry(
                'Unpin Workspace',
                LucideIcons.pinOff,
                () => setPinned(workspace, pinned: false),
              )
            : entry(
                'Pin Workspace',
                LucideIcons.pin,
                () => setPinned(workspace, pinned: true),
              ),
        if (hasChildren) ...[
          entry(
            'Pin Workspace Tree',
            LucideIcons.pin,
            () => setTreePinned(workspace, pinned: true),
          ),
          entry(
            'Unpin Workspace Tree',
            LucideIcons.pinOff,
            () => setTreePinned(workspace, pinned: false),
          ),
        ],
        entry('Manage Tags', LucideIcons.tag, () => manageTags(workspace)),
        entry(
          'Set Parent Workspace',
          LucideIcons.link,
          () => chooseParent(workspace),
        ),
        if (workspace.hasParent)
          entry(
            'Clear Parent Workspace',
            LucideIcons.x,
            () => clearParent(workspace),
          ),
      ],
      if (sections) ...[
        entry(
          'Set Section',
          LucideIcons.folder,
          () => chooseSection(workspace),
        ),
        if (workspace.sectionId != null)
          entry(
            'Clear Section',
            LucideIcons.folderX,
            () => clearSection(workspace),
          ),
      ],
      if (canChange) MenuEntry.divider,
      if (shared)
        entry(
          'Open in Browser',
          LucideIcons.externalLink,
          () => openRepository(workspace),
        ),
      entry('Copy Path', LucideIcons.copy, () => copyPath(workspace)),
      if (canChange) ...[
        MenuEntry.divider,
        if (workspace.isArchived) ...[
          if (archives)
            entry(
              'Restore',
              LucideIcons.archiveRestore,
              () => restore(workspace),
            ),
        ] else ...[
          if (shared) entry('Sleep', LucideIcons.moon, () => sleep(workspace)),
          if (archives && !workspace.isMain)
            entry('Archive', LucideIcons.archive, () => archive(workspace)),
        ],
        .new(
          label: 'Remove',
          icon: LucideIcons.trash2,
          onSelected: workspace.isMain ? null : () => remove(workspace),
        ),
      ],
    ];
  }
}
