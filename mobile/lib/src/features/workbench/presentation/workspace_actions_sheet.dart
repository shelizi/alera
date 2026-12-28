import 'package:alera_mobile/src/features/runtime/domain/workspace_branch_removal.dart';
import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/workbench/presentation/section_picker_sheet.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/chips/alera_chip.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_listing_tree.dart';
import 'package:alera_mobile/src/features/workbench/presentation/delete_workspace_dialog.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_removal_error_text.dart';
import 'package:alera_mobile/src/features/workbench/presentation/parent_picker_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/sleep_workspace_dialog.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_tags_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_branch_picker.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_branch_switch.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_navigation.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_status_screen.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter/services.dart';
import 'package:url_launcher/url_launcher.dart';

enum _WorkspaceAction {
  rename,
  pin,
  unpin,
  pinTree,
  unpinTree,
  tags,
  configureParent,
  unlinkParent,
  setSection,
  clearSection,
  openRepository,
  copyPath,
  openBranch,
  switchBranch,
  browseFiles,
  sourceControl,
  sleep,
  archive,
  delete,
}

/// Long-press actions for one workspace row. Mutating entries only appear
/// when the runtime advertises the mobile mutations capability.
Future<void> showWorkspaceActionsSheet(
  BuildContext context,
  WidgetRef ref, {
  required String hostId,
  required WorkspaceSummary workspace,
  required WorkspaceListData data,
}) async {
  if (!data.supportsMutations) {
    return;
  }
  final hasDescendants = workspaceDescendantIds(
    data.workspaces,
    workspace.id,
  ).isNotEmpty;
  final action = await showModalBottomSheet<_WorkspaceAction>(
    context: context,
    isScrollControlled: true,
    builder: (context) => SafeArea(
      child: ConstrainedBox(
        constraints: BoxConstraints(
          maxHeight: MediaQuery.sizeOf(context).height * 0.85,
        ),
        child: Column(
          mainAxisSize: .min,
          children: <Widget>[
            _WorkspaceActionsHeader(workspace: workspace),
            const Divider(height: 1),
            Flexible(
              child: ListView(
                shrinkWrap: true,
                children: <Widget>[
                  ListTile(
                    leading: const Icon(AleraIcons.edit, size: 20),
                    title: const MobileText('Rename'),
                    onTap: () =>
                        Navigator.of(context).pop(_WorkspaceAction.rename),
                  ),
                  ListTile(
                    leading: Icon(
                      workspace.isPinned ? AleraIcons.pinOff : AleraIcons.pin,
                      size: 20,
                    ),
                    title: MobileText(
                      workspace.isPinned ? 'Unpin Workspace' : 'Pin Workspace',
                    ),
                    onTap: () => Navigator.of(context).pop(
                      workspace.isPinned
                          ? _WorkspaceAction.unpin
                          : _WorkspaceAction.pin,
                    ),
                  ),
                  if (hasDescendants)
                    ListTile(
                      leading: const Icon(AleraIcons.pin, size: 20),
                      title: const MobileText('Pin Workspace Tree'),
                      onTap: () =>
                          Navigator.of(context).pop(_WorkspaceAction.pinTree),
                    ),
                  if (hasDescendants)
                    ListTile(
                      leading: const Icon(AleraIcons.pinOff, size: 20),
                      title: const MobileText('Unpin Workspace Tree'),
                      onTap: () =>
                          Navigator.of(context).pop(_WorkspaceAction.unpinTree),
                    ),
                  ListTile(
                    leading: const Icon(AleraIcons.tag, size: 20),
                    title: const MobileText('Manage Tags'),
                    onTap: () =>
                        Navigator.of(context).pop(_WorkspaceAction.tags),
                  ),
                  ListTile(
                    leading: const Icon(AleraIcons.link, size: 20),
                    title: const MobileText('Set Parent Workspace'),
                    onTap: () =>
                        Navigator.of(context)
                            .pop(_WorkspaceAction.configureParent),
                  ),
                  if (workspace.hasParent)
                    ListTile(
                      leading: const Icon(AleraIcons.close, size: 20),
                      title: const MobileText('Clear Parent Workspace'),
                      onTap: () =>
                          Navigator.of(context)
                              .pop(_WorkspaceAction.unlinkParent),
                    ),
                  if (data.supportsSections)
                    ListTile(
                      leading: const Icon(AleraIcons.folder, size: 20),
                      title: const MobileText('Set Section'),
                      onTap: () =>
                          Navigator.pop(context, _WorkspaceAction.setSection),
                    ),
                  if (data.supportsSections && workspace.sectionId != null)
                    ListTile(
                      leading: const Icon(AleraIcons.folderOff, size: 20),
                      title: const MobileText('Clear Section'),
                      onTap: () =>
                          Navigator.pop(context, _WorkspaceAction.clearSection),
                    ),
                  ListTile(
                    leading: const Icon(AleraIcons.external, size: 20),
                    title: const MobileText('Open in Browser'),
                    onTap: () =>
                        Navigator.of(context)
                            .pop(_WorkspaceAction.openRepository),
                  ),
                  ListTile(
                    leading: const Icon(AleraIcons.copy, size: 20),
                    title: const MobileText('Copy Path'),
                    onTap: () =>
                        Navigator.of(context).pop(_WorkspaceAction.copyPath),
                  ),
                  ListTile(
                    leading: const Icon(AleraIcons.gitBranch, size: 20),
                    title: const MobileText('Open Another Branch'),
                    onTap: () =>
                        Navigator.of(context).pop(_WorkspaceAction.openBranch),
                  ),
                  if (data.supportsWorkspaceBranchSwitch &&
                      !workspace.isArchived &&
                      workspace.branch != null &&
                      data.projects.any(
                        (project) =>
                            project.id == workspace.projectId &&
                            project.supportsLinkedWorkspaces,
                      ))
                    ListTile(
                      leading: const Icon(Icons.swap_horiz, size: 20),
                      title: const MobileText('Switch Branch in Place'),
                      onTap: () =>
                          Navigator.of(context)
                              .pop(_WorkspaceAction.switchBranch),
                    ),
                  if (data.supportsWorkspaceFiles)
                    ListTile(
                      leading: const Icon(AleraIcons.folderOpen, size: 20),
                      title: const MobileText('Browse Files'),
                      onTap: () =>
                          Navigator.of(context)
                              .pop(_WorkspaceAction.browseFiles),
                    ),
                  if (data.supportsWorkspaceGitStatus)
                    ListTile(
                      leading: const Icon(AleraIcons.gitBranch, size: 20),
                      title: const MobileText('Source Control'),
                      onTap: () =>
                          Navigator.of(context)
                              .pop(_WorkspaceAction.sourceControl),
                    ),
                  ListTile(
                    leading: const Icon(AleraIcons.theme, size: 20),
                    title: const MobileText('Sleep'),
                    onTap: () =>
                        Navigator.of(context).pop(_WorkspaceAction.sleep),
                  ),
                  if (!workspace.isMain &&
                      !workspace.isArchived &&
                      data.supportsWorkspaceArchive)
                    ListTile(
                      leading: const Icon(Icons.archive_outlined, size: 20),
                      title: const MobileText('Archive Workspace'),
                      onTap: () =>
                          Navigator.of(context).pop(_WorkspaceAction.archive),
                    ),
                  if (!workspace.isMain)
                    ListTile(
                      leading: Icon(
                        AleraIcons.delete,
                        size: 20,
                        color: Theme.of(context).colorScheme.error,
                      ),
                      title: MobileText(
                        'Remove',
                        style: TextStyle(
                          color: Theme.of(context).colorScheme.error,
                        ),
                      ),
                      onTap: () =>
                          Navigator.of(context).pop(_WorkspaceAction.delete),
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    ),
  );
  if (action == null || !context.mounted) {
    return;
  }
  final controller = ref.read(workspaceListControllerProvider(hostId).notifier);
  try {
    switch (action) {
      case _WorkspaceAction.rename:
        final name = await _promptForWorkspaceName(context, workspace.name);
        if (name != null) await controller.renameWorkspace(workspace.id, name);
      case _WorkspaceAction.pin:
        await controller.setPinned(workspace.id, true);
      case _WorkspaceAction.unpin:
        await controller.setPinned(workspace.id, false);
      case _WorkspaceAction.pinTree:
        await controller.setTreePinned(workspace.id, true);
      case _WorkspaceAction.unpinTree:
        await controller.setTreePinned(workspace.id, false);
      case _WorkspaceAction.configureParent:
        final parentId = await showParentPickerSheet(
          context,
          child: workspace,
          workspaces: data.workspaces,
          projects: data.projects,
        );
        if (parentId != null) {
          await controller.linkParent(
            childWorkspaceId: workspace.id,
            parentWorkspaceId: parentId,
          );
        }
      case _WorkspaceAction.unlinkParent:
        await controller.unlinkParent(workspace);
      case _WorkspaceAction.setSection:
        await showSectionPickerSheet(
          context,
          hostId: hostId,
          workspace: workspace,
        );
      case _WorkspaceAction.clearSection:
        await controller.setSection(workspace.id, null);
      case _WorkspaceAction.tags:
        await showWorkspaceTagsSheet(
          context,
          ref,
          hostId: hostId,
          workspace: workspace,
          data: data,
        );
      case _WorkspaceAction.openRepository:
        final remote = await controller.repositoryRemoteUrl(workspace.id);
        final uri = remote == null ? null : _repositoryUri(remote);
        if (uri == null || !await launchUrl(uri)) {
          throw StateError('Repository URL is not available.');
        }
      case _WorkspaceAction.copyPath:
        await Clipboard.setData(ClipboardData(text: workspace.path));
        if (context.mounted) {
          ScaffoldMessenger.of(context).showSnackBar(
            const SnackBar(content: MobileText('Workspace path copied')),
          );
        }
      case _WorkspaceAction.openBranch:
        final client = await ref.read(workspaceClientProvider(hostId).future);
        final branches = await client.listBranches(workspace.projectId);
        if (!context.mounted) return;
        final selectedBranch = await chooseWorkspaceBranch(
          context,
          projectId: workspace.projectId,
          localBranches: branches.localBranches,
          workspaces: data.workspaces,
          currentBranch: workspace.branch,
          favoritesClient: client is MobileProjectBranchFavoritesClient
              ? client as MobileProjectBranchFavoritesClient
              : null,
        );
        if (selectedBranch == null || !context.mounted) return;
        final existing = findExistingBranchWorkspace(
          data.workspaces,
          workspace.projectId,
          selectedBranch,
        );
        final destination =
            existing ??
            (await controller.createWorkspace(
              projectId: workspace.projectId,
              branch: selectedBranch,
              reuseExistingBranch: true,
            )).workspace;
        if (!context.mounted) return;
        Navigator.of(context).push(
          MaterialPageRoute<void>(
            builder: (_) =>
                WorkspaceTabsScreen(hostId: hostId, workspace: destination),
          ),
        );
      case _WorkspaceAction.switchBranch:
        await showSwitchWorkspaceBranch(
          context,
          ref,
          hostId: hostId,
          workspace: workspace,
        );
      case _WorkspaceAction.browseFiles:
        final client = await ref.read(
          hostConnectionControllerProvider(hostId).future,
        );
        if (!context.mounted) return;
        await openMobileWorkspaceFiles(
          context,
          client: client,
          hostId: hostId,
          workspace: workspace,
        );
      case _WorkspaceAction.sourceControl:
        Navigator.of(context).push(
          MaterialPageRoute<void>(
            builder: (_) => WorkspaceGitStatusScreen(
              hostId: hostId,
              workspaceId: workspace.id,
              workspaceName: workspace.name,
            ),
          ),
        );
      case _WorkspaceAction.sleep:
        final confirmed = await showSleepWorkspaceDialog(
          context,
          workspace: workspace,
        );
        if (confirmed) {
          await controller.sleepWorkspace(workspace.id);
        }
      case _WorkspaceAction.archive:
        final confirmed = await showDialog<bool>(
          context: context,
          builder: (context) => AleraConfirmDialog(
            title: mobileText(context, 'Archive Workspace?'),
            message: mobileText(
              context,
              'Close all tabs and terminals in "{name}" and move it to Archived Workspaces. The workspace, branch, files, tags and section are preserved.',
              {'name': workspace.name},
            ),

            confirmLabel: mobileText(context, 'Archive'),
            cancelLabel: mobileText(context, 'Cancel'),
            destructive: true,
          ),
        );
        if (confirmed == true && context.mounted) {
          await controller.archiveWorkspace(workspace);
          if (context.mounted) {
            ScaffoldMessenger.of(context).showSnackBar(
              const SnackBar(content: MobileText('Workspace archived')),
            );
          }
        }
      case _WorkspaceAction.delete:
        await _confirmAndDelete(context, controller, workspace, data);
    }
  } on Object catch (error) {
    if (context.mounted) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: MobileText(
            'Workspace action failed: {error}',
            values: {'error': workspaceRemovalErrorText(context, error)},
          ),
        ),
      );
    }
  }
}

class const _WorkspaceActionsHeader({required final WorkspaceSummary workspace})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final branch = workspace.branch?.trim();
    final tags = _workspaceTagLabels(workspace);
    return Padding(
      padding: const EdgeInsets.fromLTRB(
        AleraTokens.space16,
        AleraTokens.space16,
        AleraTokens.space16,
        AleraTokens.space12,
      ),
      child: Column(
        crossAxisAlignment: .start,
        children: <Widget>[
          Row(
            children: <Widget>[
              Expanded(
                child: Text(
                  workspace.name,
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: theme.textTheme.titleMedium?.copyWith(
                    fontWeight: .w600,
                  ),
                ),
              ),
              if (workspace.isMain) ...<Widget>[
                const SizedBox(width: AleraTokens.space8),
                const Icon(
                  AleraIcons.workspaceMain,
                  size: 16,
                  color: AleraTokens.foregroundMuted,
                ),
              ],
            ],
          ),
          if (branch != null && branch.isNotEmpty) ...<Widget>[
            const SizedBox(height: AleraTokens.space8),
            Row(
              children: <Widget>[
                const Icon(
                  AleraIcons.gitBranch,
                  size: 14,
                  color: AleraTokens.foregroundMuted,
                ),
                const SizedBox(width: AleraTokens.space6),
                Expanded(
                  child: Text(
                    branch,
                    maxLines: 1,
                    overflow: .ellipsis,
                    style: theme.textTheme.bodyMedium?.copyWith(
                      color: AleraTokens.foregroundMuted,
                      fontFamily: AleraTokens.monoFontFamily,
                    ),
                  ),
                ),
              ],
            ),
          ],
          if (tags.isNotEmpty) ...<Widget>[
            const SizedBox(height: AleraTokens.space8),
            Wrap(
              spacing: AleraTokens.space6,
              runSpacing: AleraTokens.space6,
              children: <Widget>[
                for (final tag in tags)
                  AleraChip(label: tag, leading: AleraIcons.tag),
              ],
            ),
          ],
        ],
      ),
    );
  }
}

List<String> _workspaceTagLabels(WorkspaceSummary workspace) {
  final names = workspace.tagNames
      .map((tag) => tag.trim())
      .where((tag) => tag.isNotEmpty)
      .toList(growable: false);
  if (names.isNotEmpty) {
    return names;
  }
  return workspace.tagIds
      .map((tag) => tag.trim())
      .where((tag) => tag.isNotEmpty)
      .toList(growable: false);
}

Future<void> _confirmAndDelete(
  BuildContext context,
  WorkspaceListController controller,
  WorkspaceSummary workspace,
  WorkspaceListData data,
) async {
  var cascadeCount = 1;
  try {
    cascadeCount = (await controller.cascadePreview(workspace.id)).length;
  } on Object {
    // The preview is advisory; deletion still confirms explicitly.
  }
  if (!context.mounted) {
    return;
  }
  // Without the question there is no choice either, so the branch stays.
  final deleteBranch = data.confirmWorkspaceRemoval
      ? await showDeleteWorkspaceDialog(
          context,
          workspace: workspace,
          cascadeCount: cascadeCount,
          offersBranchRemoval: data.supportsBranchRemoval,
        )
      : false;
  if (deleteBranch == null || !context.mounted) {
    return;
  }
  final messenger = ScaffoldMessenger.of(context);
  String? confirmedTip;
  while (true) {
    messenger.showSnackBar(
      SnackBar(
        content: MobileText(
          'Removing {name}',
          values: {'name': workspace.name},
        ),
      ),
    );
    try {
      await controller.deleteWorkspace(
        workspace,
        branchRemoval: deleteBranch
            ? WorkspaceBranchRemoval(confirmedUnmergedTip: confirmedTip)
            : null,
      );
      break;
    } on WorkspaceBranchNotMergedException catch (unmerged) {
      messenger.hideCurrentSnackBar();
      if (!context.mounted ||
          !await confirmUnmergedBranchRemoval(context, unmerged)) {
        return;
      }
      confirmedTip = unmerged.tip;
    }
  }
  messenger.showSnackBar(
    SnackBar(
      content: MobileText('Removed {name}', values: {'name': workspace.name}),
    ),
  );
}

Future<String?> _promptForWorkspaceName(
  BuildContext context,
  String currentName,
) async {
  final controller = TextEditingController(text: currentName);
  controller.selection = TextSelection.collapsed(offset: currentName.length);
  try {
    return await showDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        title: const MobileText('Rename Workspace'),
        content: TextField(
          controller: controller,
          autofocus: true,
          decoration: InputDecoration(
            labelText: mobileText(context, 'Workspace Name'),
          ),
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed: () {
              final value = controller.text.trim();
              if (value.isNotEmpty) Navigator.of(context).pop(value);
            },
            child: const MobileText('Rename'),
          ),
        ],
      ),
    );
  } finally {
    controller.dispose();
  }
}

Uri? _repositoryUri(String remote) {
  var value = remote.trim();
  final scp = RegExp(r'^[^@]+@([^:]+):(.+)$').firstMatch(value);
  if (scp != null) {
    value = 'https://${scp.group(1)}/${scp.group(2)}';
  } else {
    final uri = Uri.tryParse(value);
    if (uri?.scheme == 'ssh' && uri != null) {
      value = 'https://${uri.host}${uri.path}';
    }
  }
  if (value.endsWith('.git')) value = value.substring(0, value.length - 4);
  final uri = Uri.tryParse(value);
  return uri != null && uri.hasScheme ? uri : null;
}
