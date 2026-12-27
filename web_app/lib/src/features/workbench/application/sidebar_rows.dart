import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_agents.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_row.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_sorter.dart';

/// Lists projects and workspaces by the same rules as the desktop's
/// `buildSidebarRows`, so that both show the same groups in the same order.
class SidebarListing {
  SidebarListing({
    required this.projects,
    required List<WorkspaceSummary> workspaces,
    required this.prefs,
    this.sections = const [],
    Iterable<AgentPresenceSummary> agents = const [],
    this.activity,
    this.lastUsed = const {},
    this.terminalCounts = const {},
    this.selectedId,
    this.expandedBuckets = const {},
    String query = '',
    DateTime? now,
  }) : _query = query.trim().toLowerCase(),
       _now = now ?? DateTime.now().toUtc() {
    for (final workspace in workspaces) {
      // A workspace on its way out is neither listed nor archived.
      if (workspace.isArchived && workspace.status != 'active') continue;
      (_byProject[workspace.projectId] ??= []).add(workspace);
    }
    for (final agent in agents) {
      (_agents[agent.workspaceId] ??= []).add(.of(agent, activity));
    }
  }

  final List<ProjectSummary> projects;
  final List<WorkspaceSectionSummary> sections;
  final MobileViewPrefs prefs;
  final Map<String, MobileAgentActivity>? activity;
  final Map<String, DateTime> lastUsed;
  final Map<String, int> terminalCounts;
  final String? selectedId;
  final Set<String> expandedBuckets;
  final String _query;
  final DateTime _now;

  final _byProject = <String, List<WorkspaceSummary>>{};
  final _agents = <String, List<SidebarAgent>>{};
  late final _projectById = {for (final it in projects) it.id: it};
  late final _sectionById = {for (final it in sections) it.id: it};
  late final _sorter = SidebarSorter(
    prefs: prefs,
    lastUsed: lastUsed,
    now: _now,
    hasTerminals: _hasTerminals,
    agentsOf: _agentsOf,
  );

  late final List<ProjectSummary> _shownProjects = _sorter.projects(
    [
      for (final project in projects)
        if (prefs.selectedProjectIds.isEmpty ||
            prefs.selectedProjectIds.contains(project.id))
          project,
    ],
    shown: (project) => [
      for (final it in _byProject[project.id] ?? const <WorkspaceSummary>[])
        if (_visible(project, it)) it,
    ],
  );

  List<SidebarRow> rows() {
    final rows = <SidebarRow>[];
    _addPinned(rows);
    final hasPinned = rows.isNotEmpty;
    switch (prefs.groupBy) {
      case .project:
        _addProjects(rows);
      case .section:
        _addSections(rows);
      case .none:
        _addFlat(rows, hasPinned: hasPinned);
    }
    return rows;
  }

  /// The number beside the title, whatever is collapsed.
  int get visibleCount =>
      [for (final project in _shownProjects) ..._live(project, below: false)]
          .length;

  /// [deep] also looks into the groups that are collapsed now.
  SidebarCollapseTargets collapseTargets({bool deep = false}) {
    final targets = (
      sections: <String?>{},
      projects: <String>{},
      parents: <String>{},
      workspaces: <String>{},
    );
    void addWorkspaces(List<WorkspaceSummary> workspaces) {
      final ids = {for (final workspace in workspaces) workspace.id};
      targets.workspaces.addAll(ids);
      for (final workspace in workspaces) {
        final parent = workspace.parentWorkspaceId;
        if (parent != workspace.id && ids.contains(parent)) {
          targets.parents.add(parent!);
        }
      }
    }

    switch (prefs.groupBy) {
      case .project:
        for (final project in _shownProjects) {
          final workspaces = _live(project, below: false);
          if (workspaces.isEmpty && _hidesEmptyProjects) continue;
          targets.projects.add(project.id);
          if (deep || !prefs.collapsedProjectIds.contains(project.id)) {
            addWorkspaces(workspaces);
          }
        }
      case .section:
        for (final MapEntry(key: id, value: members)
            in _sectionMembers().entries) {
          targets.sections.add(id);
          if (deep || !_sectionCollapsed(id)) addWorkspaces(members);
        }
      case .none:
        addWorkspaces([
          for (final project in _shownProjects) ..._live(project, below: false),
        ]);
    }
    return targets;
  }

  bool isCollapsed(SidebarCollapseTargets targets, Set<String> expanded) =>
      targets.sections.every(_sectionCollapsed) &&
      prefs.collapsedProjectIds.containsAll(targets.projects) &&
      prefs.collapsedParentWorkspaceIds.containsAll(targets.parents) &&
      !targets.workspaces.any(expanded.contains);

  bool _sectionCollapsed(String? id) => id == null
      ? prefs.othersSectionCollapsed
      : prefs.collapsedSectionIds.contains(id);

  bool get _hidesEmptyProjects =>
      _query.isNotEmpty ||
      prefs.selectedTagIds.isNotEmpty ||
      prefs.workspaceKindFilter != .all ||
      prefs.showActiveWorkspacesOnly;

  List<SidebarAgent> _agentsOf(String workspaceId) =>
      _agents[workspaceId] ?? const [];

  bool _hasTerminals(WorkspaceSummary workspace) =>
      (terminalCounts[workspace.id] ?? 0) > 0 ||
      _agents.containsKey(workspace.id);

  bool _visible(ProjectSummary project, WorkspaceSummary workspace) {
    if (prefs.workspaceKindFilter != .all &&
        workspace.isMain != (prefs.workspaceKindFilter == .defaultOnly)) {
      return false;
    }
    if (prefs.selectedTagIds.isNotEmpty &&
        !workspace.tagIds.any(prefs.selectedTagIds.contains)) {
      return false;
    }
    if (prefs.showActiveWorkspacesOnly && !_hasTerminals(workspace)) {
      return false;
    }
    return _query.isEmpty ||
        [
          project.name,
          workspace.name,
          workspace.branch,
          workspace.sourceBranch,
          _sectionById[workspace.sectionId]?.name,
        ].any((text) => text?.toLowerCase().contains(_query) ?? false);
  }

  /// [below] leaves out the pinned ones when they are not repeated there.
  List<WorkspaceSummary> _live(ProjectSummary project, {bool below = true}) => [
    for (final workspace
        in _byProject[project.id] ?? const <WorkspaceSummary>[])
      if (!workspace.isArchived &&
          (!below || prefs.showPinnedWorkspacesBelow || !workspace.isPinned) &&
          _visible(project, workspace))
        workspace,
  ];

  List<WorkspaceSummary> _archived(ProjectSummary project) => [
    for (final workspace
        in _byProject[project.id] ?? const <WorkspaceSummary>[])
      if (workspace.isArchived && _visible(project, workspace)) workspace,
  ];

  void _addPinned(List<SidebarRow> rows) {
    List<WorkspaceSummary> pinnedOf(ProjectSummary project) => [
      for (final workspace in _live(project, below: false))
        if (workspace.isPinned) workspace,
    ];
    final groups = [
      if (prefs.groupBy == .project && prefs.workspaceSort != .activity)
        for (final project in _shownProjects)
          _sorter.workspaces(pinnedOf(project))
      else
        _sorter.workspaces([
          for (final project in _shownProjects) ...pinnedOf(project),
        ], mainFirst: false),
    ];
    final count = groups.fold(0, (sum, group) => sum + group.length);
    if (count == 0) return;
    rows.add(
      SidebarGroupRow(
        group: .pinned,
        label: 'Pinned',
        count: count,
        collapsed: prefs.pinnedSectionCollapsed,
      ),
    );
    if (prefs.pinnedSectionCollapsed) return;
    for (final group in groups) {
      _addTree(rows, group, showProject: true, pinnedCopy: true);
    }
  }

  void _addProjects(List<SidebarRow> rows) {
    for (final project in _shownProjects) {
      final workspaces = _sorter.workspaces(_live(project));
      final archived = _sorter.workspaces(_archived(project));
      if (workspaces.isEmpty &&
          archived.isEmpty &&
          (_hidesEmptyProjects || !prefs.showPinnedWorkspacesBelow)) {
        continue;
      }
      final collapsed = prefs.collapsedProjectIds.contains(project.id);
      rows.add(
        SidebarProjectRow(
          project: project,
          count: workspaces.length,
          collapsed: collapsed,
          agents: countSidebarAgents([
            for (final workspace in workspaces) ..._agentsOf(workspace.id),
          ]),
        ),
      );
      if (collapsed) continue;
      _addLive(rows, workspaces, scope: project.id, showProject: false);
      _addBucket(
        rows,
        .archived,
        archived,
        scope: project.id,
        headerIndent: 1,
        indent: 2,
        showProject: false,
      );
    }
  }

  Map<String?, List<WorkspaceSummary>> _sectionMembers() {
    final members = <String?, List<WorkspaceSummary>>{};
    for (final project in _shownProjects) {
      for (final workspace in _live(project)) {
        final id = _sectionById.containsKey(workspace.sectionId)
            ? workspace.sectionId
            : null;
        (members[id] ??= []).add(workspace);
      }
    }
    return members;
  }

  void _addSections(List<SidebarRow> rows) {
    final members = _sectionMembers();
    int byName(WorkspaceSectionSummary a, WorkspaceSectionSummary b) =>
        a.name.toLowerCase().compareTo(b.name.toLowerCase());
    final ranks = {
      for (final MapEntry(:key, :value) in members.entries)
        key: _sorter.bestRank(value),
    };
    final ordered =
        [
          for (final section in sections)
            if (members.containsKey(section.id)) section,
        ]..sort((a, b) {
          final order = switch (prefs.sectionSort) {
            .name || .manual => byName(a, b),
            .recent => b.updatedAt.compareTo(a.updatedAt),
            .activity => compareMobileAgentActivity(
              leftActivity: ranks[a.id],
              leftName: a.name,
              rightActivity: ranks[b.id],
              rightName: b.name,
            ),
          };
          return order != 0 ? order : a.id.compareTo(b.id);
        });
    for (final section in [...ordered, if (members.containsKey(null)) null]) {
      final workspaces = members[section?.id]!;
      final collapsed = _sectionCollapsed(section?.id);
      rows.add(
        SidebarGroupRow(
          group: .section,
          label: section?.name ?? 'Others',
          count: workspaces.length,
          collapsed: collapsed,
          scope: section?.id ?? 'others',
          section: section,
        ),
      );
      if (collapsed) continue;
      _addLive(
        rows,
        _sorter.workspaces(workspaces),
        scope: section?.id ?? 'others',
        showProject: true,
      );
    }
    _addBucket(
      rows,
      .archived,
      _sorter.workspaces([
        for (final project in _shownProjects) ..._archived(project),
      ]),
      scope: 'global',
      headerIndent: 0,
      indent: 1,
      showProject: true,
    );
  }

  void _addFlat(List<SidebarRow> rows, {required bool hasPinned}) {
    final (:active, :inactive) = _split(
      _sorter.workspaces([
        for (final project in _shownProjects) ..._live(project),
      ], mainFirst: false),
    );
    // A lone All would only add a click.
    final header = hasPinned && active.isNotEmpty;
    if (header) {
      rows.add(
        SidebarGroupRow(
          group: .all,
          label: 'All',
          count: active.length,
          collapsed: prefs.allSectionCollapsed,
          divided: rows.last is SidebarWorkspaceRow,
        ),
      );
    }
    if (!header || !prefs.allSectionCollapsed) {
      _addTree(rows, active, showProject: true);
    }
    _addBucket(rows, .inactive, inactive, scope: 'global', showProject: true);
    _addBucket(
      rows,
      .archived,
      _sorter.workspaces([
        for (final project in _shownProjects) ..._archived(project),
      ], mainFirst: false),
      scope: 'global',
      showProject: true,
    );
  }

  /// Workspaces in use, then the others in a group of their own.
  void _addLive(
    List<SidebarRow> rows,
    List<WorkspaceSummary> workspaces, {
    required String scope,
    required bool showProject,
  }) {
    final (:active, :inactive) = _split(workspaces);
    _addTree(rows, active, indent: 1, showProject: showProject);
    _addBucket(
      rows,
      .inactive,
      inactive,
      scope: scope,
      headerIndent: 1,
      indent: 2,
      showProject: showProject,
    );
  }

  /// A group that starts closed. A search looks into it.
  void _addBucket(
    List<SidebarRow> rows,
    SidebarGroup group,
    List<WorkspaceSummary> workspaces, {
    required String scope,
    required bool showProject,
    int headerIndent = 0,
    int indent = 0,
  }) {
    if (workspaces.isEmpty) return;
    final collapsed =
        _query.isEmpty && !expandedBuckets.contains('${group.name}:$scope');
    rows.add(
      SidebarGroupRow(
        group: group,
        label: group == .archived ? 'Archived' : 'Not Active',
        count: workspaces.length,
        collapsed: collapsed,
        scope: scope,
        indent: headerIndent,
        divided:
            headerIndent == 0 &&
            rows.isNotEmpty &&
            rows.last is SidebarWorkspaceRow,
      ),
    );
    if (!collapsed) {
      _addTree(rows, workspaces, indent: indent, showProject: showProject);
    }
  }

  void _addTree(
    List<SidebarRow> rows,
    List<WorkspaceSummary> workspaces, {
    required bool showProject,
    int indent = 0,
    bool pinnedCopy = false,
  }) {
    for (final entry in buildWorkspaceTree(
      entries: workspaces,
      collapsedParentIds: prefs.collapsedParentWorkspaceIds,
    )) {
      rows.add(
        SidebarWorkspaceRow(
          project: _projectById[entry.workspace.projectId]!,
          entry: entry,
          indent: indent + entry.depth,
          agents: _agentsOf(entry.workspace.id),
          hasTerminals: _hasTerminals(entry.workspace),
          showProject: showProject,
          pinnedCopy: pinnedCopy,
        ),
      );
    }
  }

  /// In use are the main workspace, the open one, those with a terminal, and
  /// the parents of all these. Both lists keep the order of [workspaces].
  ({List<WorkspaceSummary> active, List<WorkspaceSummary> inactive}) _split(
    List<WorkspaceSummary> workspaces,
  ) {
    final byId = {for (final workspace in workspaces) workspace.id: workspace};
    final active = <String>{};
    for (final workspace in workspaces) {
      if (!workspace.isMain &&
          workspace.id != selectedId &&
          !_hasTerminals(workspace)) {
        continue;
      }
      WorkspaceSummary? next = workspace;
      while (next != null && active.add(next.id)) {
        next = byId[next.parentWorkspaceId];
      }
    }
    return (
      active: [...workspaces.where((it) => active.contains(it.id))],
      inactive: [...workspaces.where((it) => !active.contains(it.id))],
    );
  }
}
