import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/presentation/archived_workspaces_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/choice_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/create_workspace_dialog.dart';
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
        client: client,
        project: project,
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
    final chosen = await showDialog<Choice<String?>>(
      context: context,
      builder: (_) => ChoiceDialog(
        title: 'Move to Section',
        choices: [
          for (final section in catalog.snapshot?.sections ?? const [])
            .new(section.id, section.name),
          const .new('', 'New Section...'),
          if (workspace.sectionId != null) const .new(null, 'No Section'),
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
    ).showSnackBar(const SnackBar(content: Text('Copied the workspace path.')));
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

  Future<void> sleep(List<WorkspaceSummary> workspaces, String name) async {
    final confirmed = await confirmAction(
      context,
      title: 'Sleep $name?',
      message:
          'Its terminals and the programs running in them will stop. '
          'Files and tabs are kept.',
      action: 'Sleep',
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
      title: 'Archive ${workspace.name}?',
      message:
          'Its tabs and terminals are closed. Its files and branch are kept. '
          'Restore it from Archived.',
      action: 'Archive',
    );
    if (!confirmed || !context.mounted) return;
    await _change(() => client.archiveWorkspace(workspace.id));
  }

  Future<void> showArchived() async {
    final restored = await showDialog<WorkspaceSummary>(
      context: context,
      builder: (_) => ArchivedWorkspacesDialog(
        client: client,
        projects: catalog.projects,
        workspaces: catalog.archived,
      ),
    );
    if (restored == null || !context.mounted) return;
    ref.invalidate(hostCatalogProvider(runtimeId));
    onOpen(restored.id);
  }

  Future<void> remove(WorkspaceSummary workspace) async {
    final deleteBranch = !workspace.reusesExistingBranch;
    Future<void> remove() => _change(
      () => client.removeManagedWorkspace(
        workspace.id,
        deleteBranch: deleteBranch,
      ),
    );
    if (catalog.snapshot?.confirmWorkspaceRemoval == false) return remove();
    var children = 0;
    try {
      children = (await client.cascadePreview(workspace.id)).length - 1;
    } on Object {
      // Only used to explain what happens to them.
    }
    if (!context.mounted) return;
    final confirmed = await confirmAction(
      context,
      title: 'Remove ${workspace.name}?',
      message: [
        'Its folder is deleted from the Host, '
            'with all files that are not committed.',
        if (workspace.branch case final branch?)
          deleteBranch
              ? 'The branch $branch, which Alera created, is deleted too.'
              : 'The branch $branch is kept.',
        if (children > 0)
          'Its child workspaces are kept, but no longer nested.',
      ].join('\n'),
      action: 'Remove',
    );
    if (confirmed && context.mounted) await remove();
  }

  List<MenuEntry> menu(WorkspaceSummary workspace) {
    final shared = client.supportsWorkspaceSidebarParity && canChange;
    MenuEntry entry(
      String label,
      IconData icon,
      FutureOr<void> Function() run,
    ) => .new(label: label, icon: icon, onSelected: () => run());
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
        entry('Manage Tags', LucideIcons.tag, () => manageTags(workspace)),
        if (client.supportsWorkspaceSections)
          entry(
            'Move to Section',
            LucideIcons.listTree,
            () => chooseSection(workspace),
          ),
        entry(
          'Set Parent Workspace',
          LucideIcons.workflow,
          () => chooseParent(workspace),
        ),
        if (workspace.hasParent)
          entry(
            'Clear Parent Workspace',
            LucideIcons.unlink,
            () => clearParent(workspace),
          ),
      ],
      MenuEntry.divider,
      entry('Copy Path', LucideIcons.copy, () => copyPath(workspace)),
      if (shared) ...[
        entry(
          'Open Repository in Browser',
          LucideIcons.externalLink,
          () => openRepository(workspace),
        ),
        MenuEntry.divider,
        entry(
          'Sleep Workspace',
          LucideIcons.moon,
          () => sleep([workspace], workspace.name),
        ),
      ],
      if (canChange && !workspace.isMain) ...[
        if (client.supportsWorkspaceArchive)
          entry('Archive', LucideIcons.archive, () => archive(workspace)),
        entry('Remove Workspace', LucideIcons.trash2, () => remove(workspace)),
      ],
    ];
  }
}
