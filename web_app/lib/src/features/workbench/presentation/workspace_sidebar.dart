import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_prefs.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:alera_web/src/features/workbench/presentation/project_commands.dart';
import 'package:alera_web/src/features/workbench/presentation/sidebar_tiles.dart';
import 'package:alera_web/src/features/workbench/presentation/sidebar_view_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_commands.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_row.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Projects, their workspaces and the Agents running in them, grouped and
/// ordered as in the desktop app.
class const WorkspaceSidebar({
  super.key,
  required final String runtimeId,
  required final String? selectedId,
  required final String? selectedTabId,

  /// The Host menu, at the top.
  required final Widget header,
  required final ValueChanged<Uri> onOpenLink,

  /// Called with the terminal to show when an Agent was chosen.
  required final void Function(String workspaceId, {String? tabId}) onSelected,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceSidebar> createState() => _WorkspaceSidebarState();
}

class _WorkspaceSidebarState extends ConsumerState<WorkspaceSidebar> {
  final _search = TextEditingController();
  String _query = '';

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  void _change(MobileViewPrefs Function(MobileViewPrefs prefs) change) =>
      unawaited(
        ref
            .read(sidebarPrefsProvider(widget.runtimeId).notifier)
            .change(change),
      );

  @override
  Widget build(BuildContext context) {
    final client = ref.watch(hostConnectionProvider(widget.runtimeId)).value;
    final catalog = ref.watch(hostCatalogProvider(widget.runtimeId)).value;
    final commands = client == null || catalog == null
        ? null
        : WorkspaceCommands(
            context: context,
            ref: ref,
            runtimeId: widget.runtimeId,
            client: client,
            catalog: catalog,
            onOpen: widget.onSelected,
            onOpenLink: widget.onOpenLink,
          );
    return Material(
      color: AleraTokens.surfaceVariant,
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          SizedBox(height: AleraWebTokens.headerHeight, child: widget.header),
          const Divider(height: 1, color: AleraTokens.borderSubtle),
          _toolbar(context, commands),
          Padding(
            padding: const EdgeInsets.fromLTRB(
              AleraTokens.space8,
              0,
              AleraTokens.space8,
              AleraTokens.space8,
            ),
            child: TextField(
              controller: _search,
              decoration: InputDecoration(
                hintText: 'Search workspaces',
                prefixIcon: const Icon(
                  LucideIcons.search,
                  size: AleraWebTokens.iconMd,
                ),
                suffixIcon: _query.isEmpty
                    ? null
                    : IconButton(
                        tooltip: 'Clear Search',
                        onPressed: () {
                          _search.clear();
                          setState(() => _query = '');
                        },
                        icon: const Icon(
                          LucideIcons.x,
                          size: AleraWebTokens.iconMd,
                        ),
                      ),
              ),
              onChanged: (query) => setState(() => _query = query.trim()),
            ),
          ),
          Expanded(
            child: commands == null
                ? const SizedBox.shrink()
                : _list(context, commands),
          ),
          if (commands != null && ProjectCommands(commands).canAdd) ...[
            const Divider(height: 1, color: AleraTokens.borderSubtle),
            Padding(
              padding: const EdgeInsets.all(AleraTokens.space6),
              child: OutlinedButton.icon(
                onPressed: () => unawaited(ProjectCommands(commands).add()),
                icon: const Icon(LucideIcons.plus, size: AleraTokens.space16),
                label: const Text('Add Project'),
              ),
            ),
          ],
        ],
      ),
    );
  }

  Widget _toolbar(BuildContext context, WorkspaceCommands? commands) => Padding(
    padding: const EdgeInsets.fromLTRB(
      AleraTokens.space16,
      AleraTokens.space6,
      AleraTokens.space8,
      AleraTokens.space6,
    ),
    child: Row(
      children: [
        Expanded(
          child: Text(
            'Projects',
            style: Theme.of(context).textTheme.labelLarge
                ?.copyWith(fontWeight: .w600),
          ),
        ),
        IconAction(
          tooltip: 'Refresh',
          icon: LucideIcons.refreshCw,
          iconSize: AleraWebTokens.iconMd,
          onPressed: () =>
              ref.invalidate(hostCatalogProvider(widget.runtimeId)),
        ),
        IconAction(
          tooltip: 'Group, Sort and Filter',
          icon: LucideIcons.slidersHorizontal,
          iconSize: AleraWebTokens.iconMd,
          onPressed: commands == null
              ? null
              : () => unawaited(
                  showDialog<void>(
                    context: context,
                    builder: (_) => SidebarViewDialog(
                      runtimeId: widget.runtimeId,
                      catalog: commands.catalog,
                    ),
                  ),
                ),
        ),
      ],
    ),
  );

  Widget _list(BuildContext context, WorkspaceCommands commands) {
    final catalog = commands.catalog;
    if (catalog.projects.isEmpty) {
      return const AleraEmptyState(message: 'This Host has no projects yet.');
    }
    final snapshot = catalog.snapshot;
    final prefs = ref.watch(sidebarPrefsProvider(widget.runtimeId));
    final rows = buildMobileWorkspaceRows(
      sections: snapshot?.sections ?? const [],
      workspaces: catalog.workspaces,
      projects: catalog.projects,
      prefs: prefs,
      activity: snapshot?.activity ?? const {},
      agentPresence: catalog.agents,
      terminalTabCountByWorkspaceId:
          snapshot?.terminalTabCountByWorkspaceId ?? const {},
      searchQuery: _query,
    );
    final archived = catalog.archived.length;
    final showArchived =
        archived > 0 &&
        _query.isEmpty &&
        commands.canChange &&
        commands.client.supportsWorkspaceArchive;
    if (rows.isEmpty && !showArchived) {
      return const AleraEmptyState(
        message: 'No workspaces match the current filters.',
      );
    }
    return ListView.builder(
      padding: const EdgeInsets.symmetric(vertical: AleraTokens.space4),
      itemCount: rows.length + (showArchived ? 1 : 0),
      itemBuilder: (context, index) => index == rows.length
          ? SidebarGroupTile(
              icon: LucideIcons.archive,
              label: 'Archived',
              count: archived,
              expanded: false,
              onToggle: () => unawaited(commands.showArchived()),
            )
          : _row(context, commands, prefs, rows[index]),
    );
  }

  Widget _row(
    BuildContext context,
    WorkspaceCommands commands,
    MobileViewPrefs prefs,
    MobileWorkspaceRow row,
  ) {
    final catalog = commands.catalog;
    switch (row) {
      case MobilePinnedHeaderRow():
        return SidebarGroupTile(
          icon: LucideIcons.pin,
          label: 'Pinned',
          count: row.count,
          expanded: !row.collapsed,
          onToggle: () => _change(
            (prefs) => prefs.copyWith(pinnedSectionCollapsed: !row.collapsed),
          ),
        );
      case MobileAllHeaderRow():
        return SidebarGroupTile(
          icon: LucideIcons.list,
          label: 'All',
          count: row.count,
          expanded: !row.collapsed,
          onToggle: () => _change(
            (prefs) => prefs.copyWith(allSectionCollapsed: !row.collapsed),
          ),
        );
      case MobileCustomSectionHeaderRow():
        final section = row.section;
        return SidebarGroupTile(
          icon: LucideIcons.listTree,
          label: section?.name ?? 'Others',
          count: row.count,
          expanded: !row.collapsed,
          onToggle: () => _change(
            (prefs) => section == null
                ? prefs.copyWith(othersSectionCollapsed: !row.collapsed)
                : prefs.copyWith(
                    collapsedSectionIds: toggled(
                      prefs.collapsedSectionIds,
                      section.id,
                    ),
                  ),
          ),
        );
      case MobileProjectHeaderRow():
        final project = catalog.projects
            .where((project) => project.id == row.projectId)
            .firstOrNull;
        final menu = project == null
            ? const <MenuEntry>[]
            : ProjectCommands(commands).menu(project);
        return SidebarGroupTile(
          key: ValueKey('project-${row.projectId}'),
          icon: LucideIcons.folder,
          label: row.projectName,
          count: row.count,
          expanded: !row.collapsed,
          badges: [
            if (row.collapsed)
              for (final group in groupWorkspaceAgentRuns([
                for (final workspace in catalog.workspacesOf(row.projectId))
                  ...catalog.agentsOf(workspace.id),
              ]))
                Row(
                  spacing: AleraTokens.space2,
                  children: [
                    AgentRunStateIndicator(
                      status: group.runs.first,
                      size: AleraTokens.iconSm,
                    ),
                    Text(
                      '${group.runs.length}',
                      style: Theme.of(context).textTheme.labelSmall,
                    ),
                  ],
                ),
          ],
          onToggle: () => _change(
            (prefs) => prefs.copyWith(
              collapsedProjectIds: toggled(
                prefs.collapsedProjectIds,
                row.projectId,
              ),
            ),
          ),
          onCreate:
              commands.canChange && (project?.supportsLinkedWorkspaces ?? false)
              ? () => unawaited(commands.create(project!))
              : null,
          onContextMenu: menu.isEmpty
              ? null
              : (position) =>
                    unawaited(showContextMenu(context, position, menu)),
        );
      case MobileWorkspaceEntryRow():
        final workspace = row.entry.workspace;
        return WorkspaceRow(
          key: ValueKey((workspace.id, row.isPinnedCopy)),
          entry: row.entry,
          agents: catalog.agentsOf(workspace.id),
          active: workspace.id == widget.selectedId,
          activeTabId: widget.selectedTabId,
          hasTerminals:
              (catalog.snapshot?.terminalTabCountByWorkspaceId[workspace.id] ??
                  0) >
              0,
          projectName:
              row.isPinnedCopy ||
                  prefs.groupBy != MobileWorkspaceGroupBy.project
              ? catalog.projects
                    .where((project) => project.id == workspace.projectId)
                    .firstOrNull
                    ?.name
              : null,
          onOpen: ({tabId}) => widget.onSelected(workspace.id, tabId: tabId),
          onToggleChildren: () => _change(
            (prefs) => prefs.copyWith(
              collapsedParentWorkspaceIds: toggled(
                prefs.collapsedParentWorkspaceIds,
                workspace.id,
              ),
            ),
          ),
          onContextMenu: (position) => unawaited(
            showContextMenu(context, position, commands.menu(workspace)),
          ),
        );
    }
  }
}
