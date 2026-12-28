part of 'workbench_listing.dart';

extension _LiveWorkspaceGroups on _WorkbenchSidebarRowBuilder {
  ({List<Workspace> active, List<Workspace> inactive}) _splitBySidebarActivity(
    List<Workspace> workspaces,
  ) {
    return partitionSidebarWorkspacesByActivity(
      workspaces,
      selectedWorkspaceId: state.activeWorkspaceId,
      hasTerminal: (workspaceId) =>
          leavingWorkspaceIds.contains(workspaceId) ||
          state
              .tabsFor(workspaceId)
              .any((tab) => tab.kind == WorkspaceTabKind.terminal),
    );
  }

  /// Expanded active rows, then the Not Active block. [workspaces] is already
  /// sorted; the split keeps that order inside each group.
  void _appendLiveWorkspaceGroups(
    List<WorkbenchSidebarRow> rows, {
    required List<Workspace> workspaces,
    required String inactiveScopeId,
    required Project Function(Workspace) projectOf,
    required int baseIndent,
    required int headerIndent,
    required int inactiveIndent,
    required bool showProjectChip,
  }) {
    final split = _splitBySidebarActivity(workspaces);
    _appendWorkspaceTreeRows(
      rows,
      workspaces: split.active,
      projectOf: projectOf,
      baseIndent: baseIndent,
      showProjectChip: showProjectChip,
    );
    _appendInactiveRows(
      rows,
      scopeId: inactiveScopeId,
      workspaces: split.inactive,
      projectOf: projectOf,
      headerIndent: headerIndent,
      baseIndent: inactiveIndent,
      showProjectChip: showProjectChip,
    );
  }

  /// Emits the Not Active header followed by its rows. Collapse is
  /// session-local, same as Archived, and happens after [buildSidebarRows].
  void _appendInactiveRows(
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
      WorkbenchInactiveHeaderRow(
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
}

extension _SectionListing on _WorkbenchSidebarRowBuilder {
  void _appendSectionGroups(
    List<WorkbenchSidebarRow> rows,
    List<Project> projects,
  ) {
    final projectById = {for (final project in projects) project.id: project};
    final sectionsById = {
      for (final section in state.sections) section.id: section,
    };
    final members = <String?, List<Workspace>>{};
    final archived = <Workspace>[];
    for (final project in projects) {
      for (final workspace in state.workspacesFor(project.id)) {
        if (workspace.isArchived) {
          if (_isWorkspaceVisible(project, workspace)) {
            archived.add(workspace);
          }
          continue;
        }
        if (!_isWorkspaceVisibleBelow(project, workspace)) continue;
        final id = sectionsById.containsKey(workspace.sectionId)
            ? workspace.sectionId
            : null;
        members.putIfAbsent(id, () => []).add(workspace);
      }
    }
    final sections = state.sections
        .where((section) => members.containsKey(section.id))
        .toList();
    final ranks = <String, AgentActivityRank?>{};
    if (prefs.sectionSort == WorkbenchSortBy.activity) {
      for (final section in sections) {
        AgentActivityRank? rank;
        for (final workspace in members[section.id]!) {
          rank = bestAgentActivityRank(rank, _activityOf(workspace));
        }
        ranks[section.id] = rank;
      }
    }
    sections.sort((a, b) {
      final result = switch (prefs.sectionSort) {
        WorkbenchSortBy.name => a.name.toLowerCase().compareTo(
          b.name.toLowerCase(),
        ),
        WorkbenchSortBy.recent => b.updatedAt.compareTo(a.updatedAt),
        WorkbenchSortBy.manual => a.name.toLowerCase().compareTo(
          b.name.toLowerCase(),
        ),
        WorkbenchSortBy.activity => compareByAgentActivity(
          aActivity: ranks[a.id],
          aName: a.name,
          bActivity: ranks[b.id],
          bName: b.name,
        ),
      };
      return result != 0 ? result : a.id.compareTo(b.id);
    });
    for (final section in <WorkspaceSection?>[
      ...sections,
      if (members.containsKey(null)) null,
    ]) {
      final workspaces = members[section?.id]!;
      final collapsed = section == null
          ? prefs.othersSectionCollapsed
          : prefs.collapsedSectionIds.contains(section.id);
      rows.add(
        WorkbenchSectionHeaderRow(
          section: section,
          workspaceCount: workspaces.length,
          collapsed: collapsed,
        ),
      );
      if (collapsed) continue;
      _appendLiveWorkspaceGroups(
        rows,
        workspaces: _sortWorkspaces(workspaces, pinMainOnRecent: true),
        inactiveScopeId: section?.id ?? 'others',
        projectOf: (workspace) => projectById[workspace.projectId]!,
        baseIndent: 1,
        headerIndent: 1,
        inactiveIndent: 2,
        showProjectChip: true,
      );
    }
    _appendArchivedRows(
      rows,
      scopeId: 'global',
      workspaces: _sortWorkspaces(archived, pinMainOnRecent: true),
      projectOf: (workspace) => projectById[workspace.projectId]!,
      headerIndent: 0,
      baseIndent: 1,
      showProjectChip: true,
    );
  }
}

bool _sectionNameMatches(
  WorkbenchState state,
  Workspace workspace,
  String query,
) =>
    query.isNotEmpty &&
    state.sections.any(
      (section) =>
          section.id == workspace.sectionId &&
          section.name.toLowerCase().contains(query),
    );
