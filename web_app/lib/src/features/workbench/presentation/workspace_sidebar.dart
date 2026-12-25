import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/presentation/archived_workspaces_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/create_workspace_dialog.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Projects, their workspaces and the Agents running in them.
class const WorkspaceSidebar({
  super.key,
  required final String runtimeId,
  required final String? selectedId,

  /// Called with the terminal to show when an Agent was chosen.
  required final void Function(String workspaceId, {String? tabId}) onSelected,
}) extends ConsumerWidget {
  Future<void> _create(
    BuildContext context,
    MobileRuntimeClient client,
    HostCatalog catalog,
    ProjectSummary project,
  ) async {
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
    onSelected(result.workspace.id);
  }

  Future<void> _change(
    BuildContext context,
    WidgetRef ref,
    MobileRuntimeClient client,
    WorkspaceSummary workspace,
    _WorkspaceAction action,
  ) async {
    try {
      switch (action) {
        case .rename:
          final name = await askName(
            context,
            title: 'Rename Workspace',
            current: workspace.name,
          );
          if (name == null) return;
          await client.renameWorkspace(workspace.id, name);
        case .archive:
          final confirmed = await confirmAction(
            context,
            title: 'Archive ${workspace.name}?',
            message:
                'Its files and branch are kept. '
                'Restore it from Archived Workspaces.',
            action: 'Archive',
          );
          if (!confirmed) return;
          await client.archiveWorkspace(workspace.id);
      }
      if (context.mounted) ref.invalidate(hostCatalogProvider(runtimeId));
    } on Object catch (error) {
      if (context.mounted) showError(context, error);
    }
  }

  Future<void> _showArchived(
    BuildContext context,
    WidgetRef ref,
    MobileRuntimeClient client,
    HostCatalog catalog,
  ) async {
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
    onSelected(restored.id);
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final catalog = ref.watch(hostCatalogProvider(runtimeId)).value;
    final client = ref.watch(hostConnectionProvider(runtimeId)).value;
    if (catalog == null) return const SizedBox.shrink();
    if (catalog.projects.isEmpty) {
      return const AleraEmptyState(message: 'This Host has no projects yet.');
    }
    final canChange = client?.supportsWorkspaceMutations ?? false;
    return Material(
      color: AleraTokens.surface,
      child: ListView(
        padding: const EdgeInsets.symmetric(vertical: AleraTokens.space8),
        children: [
          for (final project in catalog.projects) ...[
            Padding(
              padding: const EdgeInsets.only(left: AleraTokens.space12),
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      project.name,
                      overflow: .ellipsis,
                      style: Theme.of(context).textTheme.labelMedium
                          ?.copyWith(color: AleraTokens.foregroundMuted),
                    ),
                  ),
                  if (canChange && project.supportsLinkedWorkspaces)
                    IconButton(
                      tooltip: 'New Workspace',
                      visualDensity: .compact,
                      onPressed: () => unawaited(
                        _create(context, client!, catalog, project),
                      ),
                      icon: const Icon(
                        LucideIcons.plus,
                        size: AleraTokens.space16,
                      ),
                    ),
                ],
              ),
            ),
            for (final workspace in catalog.workspacesOf(project.id)) ...[
              ListTile(
                key: ValueKey(workspace.id),
                dense: true,
                visualDensity: .compact,
                contentPadding: const EdgeInsets.only(
                  left: AleraTokens.space12,
                ),
                selected: workspace.id == selectedId,
                selectedTileColor: AleraTokens.accentSubtle,
                leading: Icon(
                  workspace.isMain
                      ? LucideIcons.folderGit2
                      : LucideIcons.gitBranch,
                  size: AleraTokens.space16,
                ),
                title: Text(workspace.name, overflow: .ellipsis),
                subtitle: workspace.branch == null
                    ? null
                    : Text(workspace.branch!, overflow: .ellipsis),
                trailing: canChange
                    ? _WorkspaceMenu(
                        canArchive:
                            !workspace.isMain &&
                            client!.supportsWorkspaceArchive,
                        onSelected: (action) => unawaited(
                          _change(context, ref, client!, workspace, action),
                        ),
                      )
                    : null,
                onTap: () => onSelected(workspace.id),
              ),
              for (final agent in catalog.agentsOf(workspace.id))
                _AgentTile(
                  key: ValueKey(agent.terminalSessionId),
                  agent: agent,
                  onTap: () => onSelected(workspace.id, tabId: agent.tabId),
                ),
            ],
          ],
          if (canChange &&
              client!.supportsWorkspaceArchive &&
              catalog.archived.isNotEmpty)
            ListTile(
              dense: true,
              visualDensity: .compact,
              contentPadding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space12,
              ),
              leading: const Icon(
                LucideIcons.archive,
                size: AleraTokens.space16,
              ),
              title: Text('Archived Workspaces (${catalog.archived.length})'),
              onTap: () =>
                  unawaited(_showArchived(context, ref, client, catalog)),
            ),
        ],
      ),
    );
  }
}

enum _WorkspaceAction { rename, archive }

class const _WorkspaceMenu({
  required final bool canArchive,
  required final ValueChanged<_WorkspaceAction> onSelected,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => PopupMenuButton(
    tooltip: 'Workspace Actions',
    onSelected: onSelected,
    icon: const Icon(LucideIcons.ellipsis, size: AleraTokens.space16),
    itemBuilder: (_) => [
      const PopupMenuItem(
        value: _WorkspaceAction.rename,
        child: Text('Rename'),
      ),
      if (canArchive)
        const PopupMenuItem(
          value: _WorkspaceAction.archive,
          child: Text('Archive'),
        ),
    ],
  );
}

class const _AgentTile({
  super.key,
  required final AgentPresenceSummary agent,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListTile(
    dense: true,
    visualDensity: .compact,
    contentPadding: const EdgeInsets.only(
      left: AleraTokens.space32,
      right: AleraTokens.space12,
    ),
    horizontalTitleGap: AleraTokens.space8,
    minLeadingWidth: AleraTokens.space16,
    leading: AgentIdentityIcon(
      agentType: agent.agentType,
      assetPackage: 'alera_mobile',
    ),
    title: Text(
      agent.prompt.trim().isEmpty
          ? agentRunStateLabel(agent)
          : agent.prompt.trim().split('\n').first,
      maxLines: 1,
      overflow: .ellipsis,
    ),
    trailing: AgentRunStateIndicator(status: agent),
    onTap: onTap,
  );
}
