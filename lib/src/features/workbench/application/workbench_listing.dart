import 'package:alera/src/features/workbench/domain/workspace_section.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/workbench/application/terminal_agent_identity.dart';
import 'package:alera/src/features/workbench/application/workbench_agent_activity_sort.dart';
import 'package:alera/src/features/workbench/application/workbench_listing_tree.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/application/workbench_workspace_filters.dart';
import 'package:alera/src/features/workbench/application/workspace_agent_run_groups.dart';
import 'package:alera/src/features/workbench/application/workspace_agent_status_projection.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';

part 'workbench_sidebar_rows.dart';
part 'workbench_section_listing.dart';
part 'workbench_sidebar_row_builder.dart';
part 'workbench_listing_sort.dart';

/// Builds the flat list of rows the sidebar should render for the current
/// [state]. Pure function - easy to unit test.
///
/// [lastActivityByWorkspaceId] supplies the persisted activity times that order
/// the Recent sort and break ties in the Agent Activity sort. [acknowledgedCompletions] maps a terminal session id
/// to the completion epoch the user has viewed, splitting done runs into the
/// read and unread buckets.
List<WorkbenchSidebarRow> buildSidebarRows(
  WorkbenchState state, {
  Map<String, AgentStatusEntry> agentStatuses =
      const <String, AgentStatusEntry>{},
  Map<String, TerminalAgentIdentity> agentIdentities = const {},
  Map<String, DateTime> lastActivityByWorkspaceId = const <String, DateTime>{},
  Map<String, DateTime> acknowledgedCompletions = const <String, DateTime>{},

  /// Being removed or put to sleep, or stopped with a failure. They stay out
  /// of Not Active, so their progress stays in sight.
  Set<String> leavingWorkspaceIds = const <String>{},
  DateTime? now,
  WorkspaceAgentRunProjectionCache? agentRunCache,
}) {
  agentRunCache?.retainWorkspaces(state.tabsByWorkspace);
  return _WorkbenchSidebarRowBuilder(
    state,
    agentStatuses: agentStatuses,
    agentIdentities: agentIdentities,
    lastActivityByWorkspaceId: lastActivityByWorkspaceId,
    acknowledgedCompletions: acknowledgedCompletions,
    leavingWorkspaceIds: leavingWorkspaceIds,
    now: now ?? DateTime.now().toUtc(),
    agentRunCache: agentRunCache,
  ).build();
}

WorkbenchSidebarCollapseTargets visibleSidebarCollapseTargets(
  WorkbenchState state, {
  bool includeCollapsedProjectDescendants = false,
}) {
  final prefs = state.viewPrefs;
  final query = state.searchQuery.trim().toLowerCase();
  final filtersHideEmptyProjects =
      query.isNotEmpty ||
      prefs.selectedTagIds.isNotEmpty ||
      prefs.workspaceKindFilter != WorkspaceKindFilter.all ||
      prefs.showActiveWorkspacesOnly;
  final visibleProjects = state.projects
      .where((project) => _projectVisible(prefs, project))
      .toList(growable: false);
  final sectionIds = <String>{};
  var hasOthers = false;
  final projectIds = <String>{};
  final workspaceIds = <String>{};
  final parentWorkspaceIds = <String>{};

  // Archived rows live under their own headers and are not collapse targets.
  Iterable<Workspace> visibleWorkspacesFor(Project project) {
    return state
        .workspacesFor(project.id)
        .where((workspace) => !workspace.isArchived)
        .where(
          (workspace) => _workspaceVisible(
            prefs,
            _sectionNameMatches(state, workspace, query) ? '' : query,
            project,
            workspace,
            state.tabsFor(workspace.id),
          ),
        );
  }

  void collectParentIds(Iterable<Workspace> workspaces) {
    final ids = <String>{for (final workspace in workspaces) workspace.id};
    for (final workspace in workspaces) {
      final parentId = workspace.parentWorkspaceId;
      if (parentId != null &&
          parentId != workspace.id &&
          ids.contains(parentId)) {
        parentWorkspaceIds.add(parentId);
      }
    }
  }

  switch (prefs.groupBy) {
    case WorkbenchGroupBy.project:
      for (final project in visibleProjects) {
        final workspaces = visibleWorkspacesFor(project)
            .toList(growable: false);
        if (filtersHideEmptyProjects && workspaces.isEmpty) {
          continue;
        }
        projectIds.add(project.id);
        if (includeCollapsedProjectDescendants ||
            !prefs.collapsedProjectIds.contains(project.id)) {
          workspaceIds.addAll(workspaces.map((workspace) => workspace.id));
          collectParentIds(workspaces);
        }
      }
    case WorkbenchGroupBy.section:
      final knownIds = state.sections.map((section) => section.id).toSet();
      final members = <String?, List<Workspace>>{};
      for (final project in visibleProjects) {
        for (final workspace in visibleWorkspacesFor(project)) {
          if (workspace.isPinned && !prefs.pinnedSectionCollapsed) {
            workspaceIds.add(workspace.id);
          }
          if (!prefs.showPinnedWorkspacesBelow && workspace.isPinned) continue;
          final id = knownIds.contains(workspace.sectionId)
              ? workspace.sectionId
              : null;
          members.putIfAbsent(id, () => []).add(workspace);
        }
      }
      for (final group in members.entries) {
        final id = group.key;
        if (id == null) {
          hasOthers = true;
        } else {
          sectionIds.add(id);
        }
        final collapsed = id == null
            ? prefs.othersSectionCollapsed
            : prefs.collapsedSectionIds.contains(id);
        if (includeCollapsedProjectDescendants || !collapsed) {
          workspaceIds.addAll(group.value.map((workspace) => workspace.id));
          collectParentIds(group.value);
        }
      }
    case WorkbenchGroupBy.none:
      final workspaces = <Workspace>[];
      for (final project in visibleProjects) {
        workspaces.addAll(visibleWorkspacesFor(project));
      }
      workspaceIds.addAll(workspaces.map((workspace) => workspace.id));
      collectParentIds(workspaces);
  }

  return WorkbenchSidebarCollapseTargets(
    sectionIds: sectionIds,
    hasOthers: hasOthers,
    projectIds: projectIds,
    workspaceIds: workspaceIds,
    parentWorkspaceIds: parentWorkspaceIds,
  );
}

WorkbenchViewPrefs? nextWorkbenchCollapseAllPrefs(WorkbenchState state) {
  final prefs = state.viewPrefs;
  final targets = visibleSidebarCollapseTargets(state);
  if (targets.isEmpty) {
    return null;
  }
  final allCollapsed = targets.isCollapsed(prefs);
  final actionTargets = allCollapsed
      ? visibleSidebarCollapseTargets(
          state,
          includeCollapsedProjectDescendants: true,
        )
      : targets;
  final nextSections = Set<String>.from(prefs.collapsedSectionIds);
  final nextProjects = Set<String>.from(prefs.collapsedProjectIds);
  final nextParentWorkspaces = Set<String>.from(
    prefs.collapsedParentWorkspaceIds,
  );
  final nextExpandedWorkspaces = Set<String>.from(prefs.expandedWorkspaceIds);
  if (allCollapsed) {
    nextSections.removeAll(actionTargets.sectionIds);
    nextProjects.removeAll(actionTargets.projectIds);
    nextParentWorkspaces.removeAll(actionTargets.parentWorkspaceIds);
    nextExpandedWorkspaces.addAll(actionTargets.workspaceIds);
  } else {
    nextSections.addAll(actionTargets.sectionIds);
    nextProjects.addAll(actionTargets.projectIds);
    nextParentWorkspaces.addAll(actionTargets.parentWorkspaceIds);
    nextExpandedWorkspaces.removeAll(actionTargets.workspaceIds);
  }
  return prefs.copyWith(
    collapsedSectionIds: nextSections,
    othersSectionCollapsed: actionTargets.hasOthers
        ? !allCollapsed
        : prefs.othersSectionCollapsed,
    collapsedProjectIds: nextProjects,
    collapsedParentWorkspaceIds: nextParentWorkspaces,
    expandedWorkspaceIds: nextExpandedWorkspaces,
  );
}

bool _projectVisible(WorkbenchViewPrefs prefs, Project project) {
  if (prefs.selectedProjectIds.isEmpty) {
    return true;
  }
  return prefs.selectedProjectIds.contains(project.id);
}

bool _workspaceVisible(
  WorkbenchViewPrefs prefs,
  String query,
  Project project,
  Workspace workspace,
  Iterable<WorkspaceTabRecord> tabs,
) {
  if (!workspaceMatchesKindFilter(prefs, workspace)) {
    return false;
  }
  if (!workspaceMatchesTagFilter(prefs, workspace)) {
    return false;
  }
  if (!workspaceMatchesActiveFilter(prefs, tabs)) {
    return false;
  }
  if (query.isEmpty) {
    return true;
  }
  if (project.name.toLowerCase().contains(query)) {
    return true;
  }
  if (workspace.name.toLowerCase().contains(query)) {
    return true;
  }
  if (workspace.branch?.toLowerCase().contains(query) ?? false) {
    return true;
  }
  final source = workspace.sourceBranch;
  if (source != null && source.toLowerCase().contains(query)) {
    return true;
  }
  return false;
}

/// The workspace-id order of the rendered non-pinned rows.
List<String> workspaceOrderOfRows(List<WorkbenchSidebarRow> rows) {
  return <String>[
    for (final row in rows)
      if (row is WorkbenchWorkspaceRow && !row.isPinnedCopy) row.workspace.id,
  ];
}

/// Counts the workspaces currently visible in the sidebar for the header label
/// (`Workspaces N`). Honors filters and search but ignores group collapse.
int countVisibleWorkspaces(WorkbenchState state) {
  final prefs = state.viewPrefs;
  final query = state.searchQuery.trim().toLowerCase();
  var count = 0;
  for (final project in state.projects) {
    if (!_projectVisible(prefs, project)) {
      continue;
    }
    for (final workspace in state.workspacesFor(project.id)) {
      if (!workspace.isArchived &&
          _workspaceVisible(
            prefs,
            _sectionNameMatches(state, workspace, query) ? '' : query,
            project,
            workspace,
            state.tabsFor(workspace.id),
          )) {
        count++;
      }
    }
  }
  return count;
}

/// Splits an already-sorted workspace list into the expanded active list and
/// the Not Active section.
///
/// A workspace stays expanded when it is the main checkout, the open workspace
/// or it has a terminal. Ancestors of those stay with them so a running child
/// keeps its tree. Every other workspace in [workspaces] belongs to Not Active.
({List<Workspace> active, List<Workspace> inactive})
partitionSidebarWorkspacesByActivity(
  List<Workspace> workspaces, {
  required String? selectedWorkspaceId,
  required bool Function(String workspaceId) hasTerminal,
}) {
  final byId = <String, Workspace>{
    for (final workspace in workspaces) workspace.id: workspace,
  };
  final activeIds = <String>{};

  void includeWithAncestors(Workspace workspace) {
    var current = workspace;
    final seen = <String>{};
    while (seen.add(current.id)) {
      activeIds.add(current.id);
      final parentId = current.parentWorkspaceId;
      if (parentId == null || parentId == current.id) {
        return;
      }
      final parent = byId[parentId];
      if (parent == null) {
        return;
      }
      current = parent;
    }
  }

  for (final workspace in workspaces) {
    if (workspace.isMain ||
        workspace.id == selectedWorkspaceId ||
        hasTerminal(workspace.id)) {
      includeWithAncestors(workspace);
    }
  }
  final active = <Workspace>[];
  final inactive = <Workspace>[];
  for (final workspace in workspaces) {
    (activeIds.contains(workspace.id) ? active : inactive).add(workspace);
  }
  return (active: active, inactive: inactive);
}

bool _isSidebarBucketHeader(WorkbenchSidebarRow row) =>
    row is WorkbenchInactiveHeaderRow || row is WorkbenchArchivedHeaderRow;

/// Not Active and Archived groups are collapsed on first render. Only the
/// headers the user explicitly expands during this session are omitted.
Set<String> defaultCollapsedArchivedSidebarKeys(
  List<WorkbenchSidebarRow> rows,
  Set<String> expandedKeys,
) => <String>{
  for (final row in rows)
    if (_isSidebarBucketHeader(row) && !expandedKeys.contains(row.key)) row.key,
};

/// New sessions collapse Not Active and Archived groups until they are
/// explicitly expanded. A named key alongside this marker represents one
/// expanded exception. Existing explicit collapsed sets without the marker
/// stay compatible.
const String workbenchArchivedInitiallyCollapsedMarker = 'archived:*';

/// Search temporarily reveals Not Active and Archived matches; it must not
/// mutate the user's per-session expanded groups.
Set<String> archivedSidebarCollapseKeysForQuery(
  Set<String> collapsedKeys,
  String searchQuery,
) => searchQuery.trim().isEmpty ? collapsedKeys : const <String>{};

bool archivedSidebarSectionIsCollapsed(String key, Set<String> keys) =>
    keys.contains(workbenchArchivedInitiallyCollapsedMarker)
    ? !keys.contains(key)
    : keys.contains(key);

/// Drops the workspace rows owned by collapsed Not Active and Archived
/// headers. [collapsedKeys] holds those header keys; they are session-local,
/// which is why this runs outside [buildSidebarRows].
List<WorkbenchSidebarRow> collapseArchivedSidebarRows(
  List<WorkbenchSidebarRow> rows,
  Set<String> collapsedKeys,
) {
  if (collapsedKeys.isEmpty) {
    return rows;
  }
  var hidingInactive = false;
  var hidingArchived = false;
  final result = <WorkbenchSidebarRow>[];
  for (final row in rows) {
    if (row is WorkbenchInactiveHeaderRow) {
      hidingArchived = false;
      hidingInactive = archivedSidebarSectionIsCollapsed(
        row.key,
        collapsedKeys,
      );
      result.add(row);
      continue;
    }
    if (row is WorkbenchArchivedHeaderRow) {
      hidingInactive = false;
      hidingArchived = archivedSidebarSectionIsCollapsed(
        row.key,
        collapsedKeys,
      );
      result.add(row);
      continue;
    }
    if (row is WorkbenchWorkspaceRow) {
      if (hidingInactive && !row.workspace.isArchived) {
        continue;
      }
      if (hidingArchived && row.workspace.isArchived) {
        continue;
      }
      if (hidingInactive && row.workspace.isArchived) {
        hidingInactive = false;
      }
      if (hidingArchived && !row.workspace.isArchived) {
        hidingArchived = false;
      }
    } else {
      hidingInactive = false;
      hidingArchived = false;
    }
    result.add(row);
  }
  return result;
}
