part of 'workbench_listing.dart';

class _WorkbenchSidebarRowBuilder(
  final WorkbenchState state, {
  required final Map<String, AgentStatusEntry> agentStatuses,
  required final Map<String, TerminalAgentIdentity> agentIdentities,
  required final Map<String, DateTime> lastActivityByWorkspaceId,
  required final Map<String, DateTime> acknowledgedCompletions,
  required final Set<String> leavingWorkspaceIds,
  required final DateTime now,
  required final WorkspaceAgentRunProjectionCache? agentRunCache,
}) {
  this
    : prefs = state.viewPrefs, query = state.searchQuery.trim().toLowerCase();

  final WorkbenchViewPrefs prefs;

  final String query;

  final _attentionByWorkspaceId = <String, WorkspaceAttention>{};
  final _activityByWorkspaceId = <String, AgentActivityRank?>{};
  final _agentRunsByWorkspaceId = <String, List<WorkspaceAgentRun>>{};
  final _agentGroupsByWorkspaceId = <String, List<WorkspaceAgentRunGroup>>{};

  // Manual workspace order is shared by every sibling group. Build its
  // index once per projection instead of once per project/section.
  late final _manualWorkspacePositions = <String, int>{
    for (var i = 0; i < prefs.workspaceOrder.length; i++)
      prefs.workspaceOrder[i]: i,
  };
  List<Project>? _sortedProjects;

  List<WorkbenchSidebarRow> build() {
    final visibleProjects = _visibleProjects();
    final pinnedRows = <WorkbenchSidebarRow>[];
    final pinnedWorkspaceCount = _appendPinnedWorkspaceRows(
      pinnedRows,
      visibleProjects,
    );
    final rows = <WorkbenchSidebarRow>[];
    _appendPinnedSection(rows, pinnedRows, pinnedWorkspaceCount);
    _appendWorkspaceSections(
      rows,
      visibleProjects,
      hasPinnedSection: pinnedWorkspaceCount > 0,
    );
    return rows;
  }

  List<Project> _visibleProjects() {
    final projects = <Project>[];
    for (final project in state.projects) {
      // Positive selection: when no projects are selected we show everything;
      // otherwise we show only the explicitly selected ones.
      if (_projectVisible(prefs, project)) {
        projects.add(project);
      }
    }
    return projects;
  }

  bool _isWorkspaceVisible(Project project, Workspace workspace) {
    return _workspaceVisible(
      prefs,
      _sectionNameMatches(state, workspace, query) ? '' : query,
      project,
      workspace,
      state.tabsFor(workspace.id),
    );
  }

  bool _isWorkspaceVisibleBelow(Project project, Workspace workspace) {
    return _isWorkspaceVisible(project, workspace) &&
        (prefs.showPinnedWorkspacesBelow || !workspace.isPinned);
  }

  int _appendPinnedWorkspaceRows(
    List<WorkbenchSidebarRow> rows,
    List<Project> visibleProjects,
  ) {
    // The collapsed section only needs a filtered count for its header.
    // Do not sort hidden workspaces or build their tree and agent rows.
    if (prefs.pinnedSectionCollapsed) {
      var count = 0;
      for (final project in visibleProjects) {
        for (final workspace in state.workspacesFor(project.id)) {
          if (workspace.isPinned &&
              !workspace.isArchived &&
              _isWorkspaceVisible(project, workspace)) {
            count++;
          }
        }
      }
      return count;
    }
    if (prefs.groupBy == WorkbenchGroupBy.project &&
        prefs.workspaceSort != WorkbenchSortBy.activity) {
      return _appendProjectGroupedPinnedRows(rows, visibleProjects);
    }
    return _appendGlobalPinnedRows(rows, visibleProjects);
  }

  int _appendProjectGroupedPinnedRows(
    List<WorkbenchSidebarRow> rows,
    List<Project> visibleProjects,
  ) {
    var workspaceCount = 0;
    for (final project in _sortProjects(visibleProjects)) {
      final pinned = _sortWorkspaces(
        state
            .workspacesFor(project.id)
            .where(
              (workspace) =>
                  workspace.isPinned &&
                  !workspace.isArchived &&
                  _isWorkspaceVisible(project, workspace),
            )
            .toList(),
        pinMainOnRecent: true,
      );
      workspaceCount += pinned.length;
      _appendWorkspaceTreeRows(
        rows,
        workspaces: pinned,
        projectOf: (_) => project,
        baseIndent: 0,
        showProjectChip: true,
        isPinnedCopy: true,
      );
    }
    return workspaceCount;
  }

  int _appendGlobalPinnedRows(
    List<WorkbenchSidebarRow> rows,
    List<Project> visibleProjects,
  ) {
    final projectByWorkspaceId = <String, Project>{};
    final pinned = <Workspace>[];
    for (final project in visibleProjects) {
      for (final workspace in state.workspacesFor(project.id)) {
        if (!workspace.isPinned ||
            workspace.isArchived ||
            !_isWorkspaceVisible(project, workspace)) {
          continue;
        }
        projectByWorkspaceId[workspace.id] = project;
        pinned.add(workspace);
      }
    }
    _appendWorkspaceTreeRows(
      rows,
      workspaces: _sortWorkspaces(pinned, pinMainOnRecent: false),
      projectOf: (workspace) => projectByWorkspaceId[workspace.id]!,
      baseIndent: 0,
      showProjectChip: true,
      isPinnedCopy: true,
    );
    return pinned.length;
  }

  void _appendPinnedSection(
    List<WorkbenchSidebarRow> rows,
    List<WorkbenchSidebarRow> pinnedRows,
    int workspaceCount,
  ) {
    if (workspaceCount == 0) {
      return;
    }
    rows.add(
      WorkbenchPinnedHeaderRow(
        workspaceCount: workspaceCount,
        collapsed: prefs.pinnedSectionCollapsed,
      ),
    );
    if (!prefs.pinnedSectionCollapsed) {
      rows.addAll(pinnedRows);
    }
  }

  void _appendWorkspaceSections(
    List<WorkbenchSidebarRow> rows,
    List<Project> visibleProjects, {
    required bool hasPinnedSection,
  }) {
    switch (prefs.groupBy) {
      case WorkbenchGroupBy.section:
        _appendSectionGroups(rows, visibleProjects);
      case WorkbenchGroupBy.project:
        _appendProjectGroups(rows, visibleProjects);
      case WorkbenchGroupBy.none:
        _appendFlatWorkspaceSection(
          rows,
          visibleProjects,
          hasPinnedSection: hasPinnedSection,
        );
    }
  }

  void _appendProjectGroups(
    List<WorkbenchSidebarRow> rows,
    List<Project> visibleProjects,
  ) {
    final filtersHideEmptyProjects =
        query.isNotEmpty ||
        prefs.selectedTagIds.isNotEmpty ||
        prefs.workspaceKindFilter != WorkspaceKindFilter.all ||
        prefs.showActiveWorkspacesOnly ||
        !prefs.showPinnedWorkspacesBelow;
    for (final project in _sortProjects(visibleProjects)) {
      final workspaces = _sortWorkspaces(
        state
            .workspacesFor(project.id)
            .where(
              (workspace) =>
                  !workspace.isArchived &&
                  _isWorkspaceVisibleBelow(project, workspace),
            )
            .toList(),
        pinMainOnRecent: true,
      );
      final archived = _sortWorkspaces(
        state
            .workspacesFor(project.id)
            .where(
              (workspace) =>
                  workspace.isArchived &&
                  _isWorkspaceVisible(project, workspace),
            )
            .toList(),
        pinMainOnRecent: true,
      );
      if (filtersHideEmptyProjects && workspaces.isEmpty && archived.isEmpty) {
        continue;
      }
      final collapsed = prefs.collapsedProjectIds.contains(project.id);
      final agentCounts = <WorkspaceAgentGroupKind, int>{};
      for (final workspace in workspaces) {
        for (final group in _agentGroupsOf(workspace.id)) {
          agentCounts.update(
            group.kind,
            (count) => count + group.runs.length,
            ifAbsent: () => group.runs.length,
          );
        }
      }
      rows.add(
        WorkbenchProjectHeaderRow(
          project: project,
          workspaceCount: workspaces.length,
          collapsed: collapsed,
          agentCounts: agentCounts,
        ),
      );
      if (collapsed) {
        continue;
      }
      _appendLiveWorkspaceGroups(
        rows,
        workspaces: workspaces,
        inactiveScopeId: project.id,
        projectOf: (_) => project,
        baseIndent: 1,
        headerIndent: 1,
        inactiveIndent: 2,
        showProjectChip: false,
      );
      _appendArchivedRows(
        rows,
        scopeId: project.id,
        workspaces: archived,
        projectOf: (_) => project,
        headerIndent: 1,
        baseIndent: 2,
        showProjectChip: false,
      );
    }
  }

  void _appendFlatWorkspaceSection(
    List<WorkbenchSidebarRow> rows,
    List<Project> visibleProjects, {
    required bool hasPinnedSection,
  }) {
    final projectByWorkspaceId = <String, Project>{};
    final workspaces = <Workspace>[];
    final archived = <Workspace>[];
    for (final project in visibleProjects) {
      for (final workspace in state.workspacesFor(project.id)) {
        if (workspace.isArchived) {
          if (_isWorkspaceVisible(project, workspace)) {
            projectByWorkspaceId[workspace.id] = project;
            archived.add(workspace);
          }
          continue;
        }
        if (!_isWorkspaceVisibleBelow(project, workspace)) {
          continue;
        }
        projectByWorkspaceId[workspace.id] = project;
        workspaces.add(workspace);
      }
    }
    final sorted = _sortWorkspaces(workspaces, pinMainOnRecent: false);
    final split = _splitBySidebarActivity(sorted);
    // The flat list only gets an "All" header when a pinned section sits
    // above the expanded active list. Not Active is its own block below.
    final showAllSection = hasPinnedSection && split.active.isNotEmpty;
    if (showAllSection) {
      rows.add(
        WorkbenchAllHeaderRow(
          workspaceCount: split.active.length,
          collapsed: prefs.allSectionCollapsed,
        ),
      );
    }
    if (!showAllSection || !prefs.allSectionCollapsed) {
      _appendWorkspaceTreeRows(
        rows,
        workspaces: split.active,
        projectOf: (workspace) => projectByWorkspaceId[workspace.id]!,
        baseIndent: 0,
        showProjectChip: true,
      );
    }
    _appendInactiveRows(
      rows,
      scopeId: 'global',
      workspaces: split.inactive,
      projectOf: (workspace) => projectByWorkspaceId[workspace.id]!,
      headerIndent: 0,
      baseIndent: 0,
      showProjectChip: true,
    );
    _appendArchivedRows(
      rows,
      scopeId: 'global',
      workspaces: _sortWorkspaces(archived, pinMainOnRecent: false),
      projectOf: (workspace) => projectByWorkspaceId[workspace.id]!,
      headerIndent: 0,
      baseIndent: 0,
      showProjectChip: true,
    );
  }

  /// Emits the Archived header followed by its rows when any archived
  /// workspaces match. The header's collapse state is session-local, so
  /// collapsing happens in the sidebar body, not here.
  void _appendArchivedRows(
    List<WorkbenchSidebarRow> rows, {
    required String scopeId,
    required List<Workspace> workspaces,
    required Project Function(Workspace) projectOf,
    required int headerIndent,
    required int baseIndent,
    required bool showProjectChip,
  }) {
    if (workspaces.isEmpty) {
      return;
    }
    rows.add(
      WorkbenchArchivedHeaderRow(
        scopeId: scopeId,
        workspaceCount: workspaces.length,
        indent: headerIndent,
      ),
    );
    _appendWorkspaceTreeRows(
      rows,
      workspaces: workspaces,
      projectOf: projectOf,
      baseIndent: baseIndent,
      showProjectChip: showProjectChip,
    );
  }

  void _appendWorkspaceTreeRows(
    List<WorkbenchSidebarRow> rows, {
    required List<Workspace> workspaces,
    required Project Function(Workspace) projectOf,
    required int baseIndent,
    required bool showProjectChip,
    bool isPinnedCopy = false,
    Set<String>? collapsedParentIds,
  }) {
    final tree = buildWorkspaceTree(
      entries: workspaces,
      collapsedParentIds:
          collapsedParentIds ?? prefs.collapsedParentWorkspaceIds,
    );
    for (final entry in tree) {
      final tabs = state.tabsFor(entry.workspace.id);
      final agentRuns = _agentRunsOf(entry.workspace.id);
      rows.add(
        WorkbenchWorkspaceRow(
          project: projectOf(entry.workspace),
          workspace: entry.workspace,
          showProjectChip: showProjectChip,
          indent: baseIndent + entry.depth,
          expanded: prefs.expandedWorkspaceIds.contains(entry.workspace.id),
          agentRuns: agentRuns,
          agentRunGroups: _agentGroupsOf(entry.workspace.id),
          hasTerminalTabs: tabs.any(
            (tab) => tab.kind == WorkspaceTabKind.terminal,
          ),
          visibleChildCount: entry.visibleChildCount,
          childrenCollapsed: entry.childrenCollapsed,
          isPinnedCopy: isPinnedCopy,
        ),
      );
    }
  }

  List<Workspace> _sortWorkspaces(
    List<Workspace> workspaces, {
    required bool pinMainOnRecent,
  }) {
    // The flat view mixes several projects, so pinning each project's main
    // worktree only applies to the name sort there; grouped mode pins it for
    // name and recent. Agent Activity never pins - urgency owns the order.
    return _sortSidebarWorkspaces(
      workspaces,
      sortBy: prefs.workspaceSort,
      manualPositions: prefs.workspaceSort == WorkbenchSortBy.manual
          ? _manualWorkspacePositions
          : const <String, int>{},
      pinMainOnRecent: pinMainOnRecent,
      activityOf: _activityOf,
      lastActivityOf: _lastActivityOf,
    );
  }

  List<Project> _sortProjects(List<Project> projects) {
    // Both pinned and regular project groups use the same visible projects.
    return _sortedProjects ??= _sortSidebarProjects(
      projects,
      sortBy: prefs.projectSort,
      manualOrder: prefs.projectOrder,
      workspacesFor: state.workspacesFor,
      workspaceVisible: _isWorkspaceVisible,
      activityOf: _activityOf,
      lastActivityOf: _lastActivityOf,
    );
  }

  /// Opening a workspace, terminal input and agent transitions are recorded
  /// as activity; creation and renames still count through `updatedAt`.
  DateTime _lastActivityOf(Workspace workspace) {
    final recorded = lastActivityByWorkspaceId[workspace.id];
    return recorded != null && recorded.isAfter(workspace.updatedAt)
        ? recorded
        : workspace.updatedAt;
  }

  /// Runs are memoized per workspace: a workspace can render twice (pinned
  /// copy plus its regular row) and project headers aggregate the same runs.
  List<WorkspaceAgentRun> _agentRunsOf(String workspaceId) {
    return _agentRunsByWorkspaceId.putIfAbsent(
      workspaceId,
      () =>
          agentRunCache?.project(
            workspaceId: workspaceId,
            tabs: state.tabsInStripOrder(workspaceId),
            agentStatuses: agentStatuses,
            agentIdentities: agentIdentities,
          ) ??
          visibleWorkspaceAgentRuns(
            tabs: state.tabsInStripOrder(workspaceId),
            agentStatuses: agentStatuses,
            agentIdentities: agentIdentities,
          ),
    );
  }

  List<WorkspaceAgentRunGroup> _agentGroupsOf(String workspaceId) {
    return _agentGroupsByWorkspaceId.putIfAbsent(
      workspaceId,
      () => groupWorkspaceAgentRuns(
        _agentRunsOf(workspaceId),
        acknowledgedCompletions: acknowledgedCompletions,
      ),
    );
  }

  WorkspaceAttention _attentionOf(Workspace workspace) {
    return _attentionByWorkspaceId.putIfAbsent(
      workspace.id,
      () => workspaceAttentionFromRuns(_agentRunsOf(workspace.id), now: now),
    );
  }

  AgentActivityRank? _activityOf(Workspace workspace) {
    if (_activityByWorkspaceId.containsKey(workspace.id)) {
      return _activityByWorkspaceId[workspace.id];
    }
    final tabs = state.tabsFor(workspace.id);
    final activity = tabs.any((tab) => tab.kind == WorkspaceTabKind.terminal)
        ? agentActivityRank(
            attention: _attentionOf(workspace),
            fallback:
                lastActivityByWorkspaceId[workspace.id] ?? workspace.updatedAt,
          )
        : null;
    _activityByWorkspaceId[workspace.id] = activity;
    return activity;
  }
}
