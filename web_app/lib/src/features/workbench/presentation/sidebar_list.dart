import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_prefs.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_row.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_session.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/domain/sidebar_order.dart';
import 'package:alera_web/src/features/workbench/presentation/path_drag.dart';
import 'package:alera_web/src/features/workbench/presentation/project_commands.dart';
import 'package:alera_web/src/features/workbench/presentation/sidebar_agents_view.dart';
import 'package:alera_web/src/features/workbench/presentation/sidebar_reorder.dart';
import 'package:alera_web/src/features/workbench/presentation/sidebar_tiles.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_commands.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_row.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_tab_commands.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Draws the rows of the sidebar and carries out what is done with them.
class const SidebarList({
  super.key,
  required final String runtimeId,
  required final List<SidebarRow> rows,
  required final String query,
  required final MobileViewPrefs prefs,
  required final WorkspaceCommands commands,
  required final String? selectedId,
  required final String? selectedTabId,
  required final void Function(String workspaceId, {String? tabId}) onSelected,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    if (rows.isEmpty) {
      return AleraEmptyState(
        message: query.trim().isEmpty
            ? context.tr('No workspaces match the current filters')
            : context.tr('No workspaces match "{query}"', {
                'query': query.trim(),
              }),
      );
    }
    final positions = {for (final (index, row) in rows.indexed) row.key: index};
    return ListView.builder(
      padding: const EdgeInsets.only(
        top: AleraTokens.space4,
        bottom: AleraTokens.space8,
      ),
      itemCount: rows.length,
      findChildIndexCallback: (key) =>
          key is ValueKey<String> ? positions[key.value] : null,
      itemBuilder: (context, index) {
        final row = rows[index];
        return KeyedSubtree(
          key: ValueKey(row.key),
          child: switch (row) {
            SidebarGroupRow() => _group(context, ref, row),
            SidebarProjectRow() => _project(context, ref, row),
            SidebarWorkspaceRow() => _workspace(context, ref, row),
          },
        );
      },
    );
  }

  void _change(
    WidgetRef ref,
    MobileViewPrefs Function(MobileViewPrefs prefs) change,
  ) => unawaited(
    ref.read(sidebarPrefsProvider(runtimeId).notifier).change(change),
  );

  Widget _group(BuildContext context, WidgetRef ref, SidebarGroupRow row) {
    final section = row.section;
    final closed = !row.collapsed;
    return SidebarGroupTile(
      icon: switch (row.group) {
        .pinned => LucideIcons.pin,
        .all => LucideIcons.list,
        .section => LucideIcons.folder,
        .inactive => LucideIcons.circleDashed,
        .archived => LucideIcons.archive,
      },
      // The name of a section is the user's own.
      label: row.section == null ? context.tr(row.label) : row.label,
      count: row.count,
      expanded: !row.collapsed,
      indent: row.indent,
      divided: row.divided,
      query: section == null ? '' : query,
      onToggle: switch (row.group) {
        .pinned => () => _change(
          ref,
          (prefs) => prefs.copyWith(pinnedSectionCollapsed: closed),
        ),
        .all => () => _change(
          ref,
          (prefs) => prefs.copyWith(allSectionCollapsed: closed),
        ),
        .section => () => _change(
          ref,
          (prefs) => section == null
              ? prefs.copyWith(othersSectionCollapsed: closed)
              : prefs.copyWith(
                  collapsedSectionIds: toggled(
                    prefs.collapsedSectionIds,
                    section.id,
                  ),
                ),
        ),
        .inactive || .archived =>
          () => ref
              .read(sidebarSessionProvider(runtimeId).notifier)
              .toggleBucket(row.key),
      },
      onContextMenu: section == null || !commands.canChange
          ? null
          : (position) => unawaited(
              showContextMenu(context, position, [
                .new(
                  label: 'Delete Section',
                  icon: LucideIcons.trash2,
                  onSelected: () => unawaited(commands.removeSection(section)),
                ),
              ]),
            ),
    );
  }

  Widget _project(BuildContext context, WidgetRef ref, SidebarProjectRow row) {
    final project = row.project;
    final menu = ProjectCommands(commands).menu(project);
    return _reorderable(
      ref,
      manual: prefs.projectSort == .manual,
      item: .new(id: project.id, siblings: 'projects'),
      label: project.name,
      saved: (prefs) => prefs.projectOrder,
      visible: rows.whereType<SidebarProjectRow>().map((it) => it.project.id),
      known: commands.catalog.projects.map((it) => it.id),
      save: (prefs, order) => prefs.copyWith(projectOrder: order),
      child: DragSource(
        data: PlaceDrag((
          projectId: project.id,
          workspaceId: null,
          tabId: null,
        )),
        label: project.name,
        icon: LucideIcons.folder,
        child: SidebarGroupTile(
          icon: row.collapsed ? LucideIcons.folder : LucideIcons.folderOpen,
          label: project.name,
          count: row.count,
          expanded: !row.collapsed,
          query: query,
          agents: row.agents,
          onToggle: () => _change(
            ref,
            (prefs) => prefs.copyWith(
              collapsedProjectIds: toggled(
                prefs.collapsedProjectIds,
                project.id,
              ),
            ),
          ),
          onCreate: commands.canChange && project.supportsLinkedWorkspaces
              ? () => unawaited(commands.create(project))
              : null,
          onContextMenu: menu.isEmpty
              ? null
              : (position) =>
                    unawaited(showContextMenu(context, position, menu)),
        ),
      ),
    );
  }

  Widget _workspace(
    BuildContext context,
    WidgetRef ref,
    SidebarWorkspaceRow row,
  ) {
    final workspace = row.workspace;
    final active = workspace.id == selectedId;
    return _reorderable(
      ref,
      manual: prefs.workspaceSort == .manual,
      item: .new(
        id: workspace.id,
        siblings: (
          workspace.projectId,
          workspace.parentWorkspaceId,
          workspace.sectionId,
          workspace.isPinned,
          workspace.isArchived,
          row.pinnedCopy,
        ),
      ),
      label: workspace.name,
      saved: (prefs) => prefs.workspaceOrder,
      visible: rows.whereType<SidebarWorkspaceRow>().map(
        (it) => it.workspace.id,
      ),
      known: commands.catalog.workspaces.map((it) => it.id),
      save: (prefs, order) => prefs.copyWith(workspaceOrder: order),
      child: WorkspaceRow(
        row: row,
        query: query,
        active: active,
        agents: row.agents.isEmpty ? null : _agents(context, ref, row, active),
        onOpen: () => workspace.isArchived
            ? unawaited(commands.restore(workspace))
            : onSelected(workspace.id),
        onToggleChildren: () => _change(
          ref,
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
      ),
    );
  }

  Widget _agents(
    BuildContext context,
    WidgetRef ref,
    SidebarWorkspaceRow row,
    bool active,
  ) {
    final id = row.workspace.id;
    final layout = ref.watch(
      workbenchLayoutControllerProvider.select(
        (layout) => (
          asList: layout.agentsAsList,
          expanded: layout.expandedAgents.contains(id),
        ),
      ),
    );
    return SidebarAgents(
      agents: row.agents,
      activeTabId: active ? selectedTabId : null,
      asList: layout.asList,
      expanded: layout.expanded,
      onToggle: () => ref
          .read(workbenchLayoutControllerProvider.notifier)
          .expandAgents(
            toggled(
              ref.read(workbenchLayoutControllerProvider).expandedAgents,
              id,
            ),
          ),
      onOpen: (tabId) => onSelected(id, tabId: tabId),
      dragOf: (tabId) => PlaceDrag((
        projectId: row.workspace.projectId,
        workspaceId: id,
        tabId: tabId,
      )),
      onClose: (tabId) => unawaited(
        WorkspaceTabCommands(
          context: context,
          ref: ref,
          client: commands.client,
          runtimeId: runtimeId,
          workspaceId: id,
        ).closeTerminal(tabId),
      ),
    );
  }

  /// Dragging only makes sense where the order on screen is the saved one.
  Widget _reorderable(
    WidgetRef ref, {
    required bool manual,
    required SidebarDrag item,
    required String label,
    required List<String> Function(MobileViewPrefs prefs) saved,
    required Iterable<String> visible,
    required Iterable<String> known,
    required MobileViewPrefs Function(MobileViewPrefs prefs, List<String> order)
    save,
    required Widget child,
  }) {
    if (!manual ||
        !prefs.supportsManualOrder ||
        prefs.groupBy != .project ||
        query.trim().isNotEmpty) {
      return child;
    }
    return SidebarReorderable(
      item: item,
      label: label,
      onDrop: (source) => _change(ref, (prefs) {
        final order = movedInSidebar(
          saved: saved(prefs),
          visible: visible,
          known: known,
          source: source,
          target: item.id,
        );
        return order == null ? prefs : save(prefs, order);
      }),
      child: child,
    );
  }
}
