// coverage:ignore-file
// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
// ignore_for_file: type=lint
// ignore_for_file: invalid_use_of_protected_member
// ignore_for_file: unused_element, unnecessary_cast, override_on_non_overriding_member
// ignore_for_file: strict_raw_type, inference_failure_on_untyped_parameter

part of 'workbench_view_prefs.dart';

class WorkbenchGroupByMapper extends EnumMapper<WorkbenchGroupBy> {
  WorkbenchGroupByMapper._();

  static WorkbenchGroupByMapper? _instance;
  static WorkbenchGroupByMapper ensureInitialized() {
    if (_instance == null) {
      MapperContainer.globals.use(_instance = WorkbenchGroupByMapper._());
    }
    return _instance!;
  }

  static WorkbenchGroupBy fromValue(dynamic value) {
    ensureInitialized();
    return MapperContainer.globals.fromValue(value);
  }

  @override
  WorkbenchGroupBy decode(dynamic value) {
    switch (value) {
      case r'none':
        return WorkbenchGroupBy.none;
      case r'project':
        return WorkbenchGroupBy.project;
      case r'section':
        return WorkbenchGroupBy.section;
      default:
        throw MapperException.unknownEnumValue(value);
    }
  }

  @override
  dynamic encode(WorkbenchGroupBy self) {
    switch (self) {
      case WorkbenchGroupBy.none:
        return r'none';
      case WorkbenchGroupBy.project:
        return r'project';
      case WorkbenchGroupBy.section:
        return r'section';
    }
  }
}

extension WorkbenchGroupByMapperExtension on WorkbenchGroupBy {
  String toValue() {
    WorkbenchGroupByMapper.ensureInitialized();
    return MapperContainer.globals.toValue<WorkbenchGroupBy>(this) as String;
  }
}

class WorkbenchSortByMapper extends EnumMapper<WorkbenchSortBy> {
  WorkbenchSortByMapper._();

  static WorkbenchSortByMapper? _instance;
  static WorkbenchSortByMapper ensureInitialized() {
    if (_instance == null) {
      MapperContainer.globals.use(_instance = WorkbenchSortByMapper._());
    }
    return _instance!;
  }

  static WorkbenchSortBy fromValue(dynamic value) {
    ensureInitialized();
    return MapperContainer.globals.fromValue(value);
  }

  @override
  WorkbenchSortBy decode(dynamic value) {
    switch (value) {
      case r'name':
        return WorkbenchSortBy.name;
      case r'recent':
        return WorkbenchSortBy.recent;
      case r'activity':
        return WorkbenchSortBy.activity;
      case r'manual':
        return WorkbenchSortBy.manual;
      default:
        throw MapperException.unknownEnumValue(value);
    }
  }

  @override
  dynamic encode(WorkbenchSortBy self) {
    switch (self) {
      case WorkbenchSortBy.name:
        return r'name';
      case WorkbenchSortBy.recent:
        return r'recent';
      case WorkbenchSortBy.activity:
        return r'activity';
      case WorkbenchSortBy.manual:
        return r'manual';
    }
  }
}

extension WorkbenchSortByMapperExtension on WorkbenchSortBy {
  String toValue() {
    WorkbenchSortByMapper.ensureInitialized();
    return MapperContainer.globals.toValue<WorkbenchSortBy>(this) as String;
  }
}

class WorkbenchContextPanelTabMapper
    extends EnumMapper<WorkbenchContextPanelTab> {
  WorkbenchContextPanelTabMapper._();

  static WorkbenchContextPanelTabMapper? _instance;
  static WorkbenchContextPanelTabMapper ensureInitialized() {
    if (_instance == null) {
      MapperContainer.globals.use(
        _instance = WorkbenchContextPanelTabMapper._(),
      );
    }
    return _instance!;
  }

  static WorkbenchContextPanelTab fromValue(dynamic value) {
    ensureInitialized();
    return MapperContainer.globals.fromValue(value);
  }

  @override
  WorkbenchContextPanelTab decode(dynamic value) {
    switch (value) {
      case r'explorer':
        return WorkbenchContextPanelTab.explorer;
      case r'search':
        return WorkbenchContextPanelTab.search;
      case r'references':
        return WorkbenchContextPanelTab.references;
      case r'gitDiff':
        return WorkbenchContextPanelTab.gitDiff;
      case r'pullRequests':
        return WorkbenchContextPanelTab.pullRequests;
      case r'agentContext':
        return WorkbenchContextPanelTab.agentContext;
      default:
        throw MapperException.unknownEnumValue(value);
    }
  }

  @override
  dynamic encode(WorkbenchContextPanelTab self) {
    switch (self) {
      case WorkbenchContextPanelTab.explorer:
        return r'explorer';
      case WorkbenchContextPanelTab.search:
        return r'search';
      case WorkbenchContextPanelTab.references:
        return r'references';
      case WorkbenchContextPanelTab.gitDiff:
        return r'gitDiff';
      case WorkbenchContextPanelTab.pullRequests:
        return r'pullRequests';
      case WorkbenchContextPanelTab.agentContext:
        return r'agentContext';
    }
  }
}

extension WorkbenchContextPanelTabMapperExtension on WorkbenchContextPanelTab {
  String toValue() {
    WorkbenchContextPanelTabMapper.ensureInitialized();
    return MapperContainer.globals.toValue<WorkbenchContextPanelTab>(this)
        as String;
  }
}

class WorkspaceExplorerModeMapper extends EnumMapper<WorkspaceExplorerMode> {
  WorkspaceExplorerModeMapper._();

  static WorkspaceExplorerModeMapper? _instance;
  static WorkspaceExplorerModeMapper ensureInitialized() {
    if (_instance == null) {
      MapperContainer.globals.use(_instance = WorkspaceExplorerModeMapper._());
    }
    return _instance!;
  }

  static WorkspaceExplorerMode fromValue(dynamic value) {
    ensureInitialized();
    return MapperContainer.globals.fromValue(value);
  }

  @override
  WorkspaceExplorerMode decode(dynamic value) {
    switch (value) {
      case r'hideIgnored':
        return WorkspaceExplorerMode.hideIgnored;
      case r'showAll':
        return WorkspaceExplorerMode.showAll;
      default:
        throw MapperException.unknownEnumValue(value);
    }
  }

  @override
  dynamic encode(WorkspaceExplorerMode self) {
    switch (self) {
      case WorkspaceExplorerMode.hideIgnored:
        return r'hideIgnored';
      case WorkspaceExplorerMode.showAll:
        return r'showAll';
    }
  }
}

extension WorkspaceExplorerModeMapperExtension on WorkspaceExplorerMode {
  String toValue() {
    WorkspaceExplorerModeMapper.ensureInitialized();
    return MapperContainer.globals.toValue<WorkspaceExplorerMode>(this)
        as String;
  }
}

class GitDiffViewModeMapper extends EnumMapper<GitDiffViewMode> {
  GitDiffViewModeMapper._();

  static GitDiffViewModeMapper? _instance;
  static GitDiffViewModeMapper ensureInitialized() {
    if (_instance == null) {
      MapperContainer.globals.use(_instance = GitDiffViewModeMapper._());
    }
    return _instance!;
  }

  static GitDiffViewMode fromValue(dynamic value) {
    ensureInitialized();
    return MapperContainer.globals.fromValue(value);
  }

  @override
  GitDiffViewMode decode(dynamic value) {
    switch (value) {
      case r'tree':
        return GitDiffViewMode.tree;
      case r'flat':
        return GitDiffViewMode.flat;
      default:
        throw MapperException.unknownEnumValue(value);
    }
  }

  @override
  dynamic encode(GitDiffViewMode self) {
    switch (self) {
      case GitDiffViewMode.tree:
        return r'tree';
      case GitDiffViewMode.flat:
        return r'flat';
    }
  }
}

extension GitDiffViewModeMapperExtension on GitDiffViewMode {
  String toValue() {
    GitDiffViewModeMapper.ensureInitialized();
    return MapperContainer.globals.toValue<GitDiffViewMode>(this) as String;
  }
}

class GitDiffGroupModeMapper extends EnumMapper<GitDiffGroupMode> {
  GitDiffGroupModeMapper._();

  static GitDiffGroupModeMapper? _instance;
  static GitDiffGroupModeMapper ensureInitialized() {
    if (_instance == null) {
      MapperContainer.globals.use(_instance = GitDiffGroupModeMapper._());
    }
    return _instance!;
  }

  static GitDiffGroupMode fromValue(dynamic value) {
    ensureInitialized();
    return MapperContainer.globals.fromValue(value);
  }

  @override
  GitDiffGroupMode decode(dynamic value) {
    switch (value) {
      case r'byArea':
        return GitDiffGroupMode.byArea;
      case r'unified':
        return GitDiffGroupMode.unified;
      default:
        throw MapperException.unknownEnumValue(value);
    }
  }

  @override
  dynamic encode(GitDiffGroupMode self) {
    switch (self) {
      case GitDiffGroupMode.byArea:
        return r'byArea';
      case GitDiffGroupMode.unified:
        return r'unified';
    }
  }
}

extension GitDiffGroupModeMapperExtension on GitDiffGroupMode {
  String toValue() {
    GitDiffGroupModeMapper.ensureInitialized();
    return MapperContainer.globals.toValue<GitDiffGroupMode>(this) as String;
  }
}

class GitDiffContentModeMapper extends EnumMapper<GitDiffContentMode> {
  GitDiffContentModeMapper._();

  static GitDiffContentModeMapper? _instance;
  static GitDiffContentModeMapper ensureInitialized() {
    if (_instance == null) {
      MapperContainer.globals.use(_instance = GitDiffContentModeMapper._());
    }
    return _instance!;
  }

  static GitDiffContentMode fromValue(dynamic value) {
    ensureInitialized();
    return MapperContainer.globals.fromValue(value);
  }

  @override
  GitDiffContentMode decode(dynamic value) {
    switch (value) {
      case r'diffOnly':
        return GitDiffContentMode.diffOnly;
      case r'fullFile':
        return GitDiffContentMode.fullFile;
      default:
        throw MapperException.unknownEnumValue(value);
    }
  }

  @override
  dynamic encode(GitDiffContentMode self) {
    switch (self) {
      case GitDiffContentMode.diffOnly:
        return r'diffOnly';
      case GitDiffContentMode.fullFile:
        return r'fullFile';
    }
  }
}

extension GitDiffContentModeMapperExtension on GitDiffContentMode {
  String toValue() {
    GitDiffContentModeMapper.ensureInitialized();
    return MapperContainer.globals.toValue<GitDiffContentMode>(this) as String;
  }
}

class GitDiffPresentationModeMapper
    extends EnumMapper<GitDiffPresentationMode> {
  GitDiffPresentationModeMapper._();

  static GitDiffPresentationModeMapper? _instance;
  static GitDiffPresentationModeMapper ensureInitialized() {
    if (_instance == null) {
      MapperContainer.globals.use(
        _instance = GitDiffPresentationModeMapper._(),
      );
    }
    return _instance!;
  }

  static GitDiffPresentationMode fromValue(dynamic value) {
    ensureInitialized();
    return MapperContainer.globals.fromValue(value);
  }

  @override
  GitDiffPresentationMode decode(dynamic value) {
    switch (value) {
      case r'unified':
        return GitDiffPresentationMode.unified;
      case r'sideBySide':
        return GitDiffPresentationMode.sideBySide;
      default:
        throw MapperException.unknownEnumValue(value);
    }
  }

  @override
  dynamic encode(GitDiffPresentationMode self) {
    switch (self) {
      case GitDiffPresentationMode.unified:
        return r'unified';
      case GitDiffPresentationMode.sideBySide:
        return r'sideBySide';
    }
  }
}

extension GitDiffPresentationModeMapperExtension on GitDiffPresentationMode {
  String toValue() {
    GitDiffPresentationModeMapper.ensureInitialized();
    return MapperContainer.globals.toValue<GitDiffPresentationMode>(this)
        as String;
  }
}

class PullRequestCreateActionMapper
    extends EnumMapper<PullRequestCreateAction> {
  PullRequestCreateActionMapper._();

  static PullRequestCreateActionMapper? _instance;
  static PullRequestCreateActionMapper ensureInitialized() {
    if (_instance == null) {
      MapperContainer.globals.use(
        _instance = PullRequestCreateActionMapper._(),
      );
    }
    return _instance!;
  }

  static PullRequestCreateAction fromValue(dynamic value) {
    ensureInitialized();
    return MapperContainer.globals.fromValue(value);
  }

  @override
  PullRequestCreateAction decode(dynamic value) {
    switch (value) {
      case r'publish':
        return PullRequestCreateAction.publish;
      case r'draft':
        return PullRequestCreateAction.draft;
      default:
        throw MapperException.unknownEnumValue(value);
    }
  }

  @override
  dynamic encode(PullRequestCreateAction self) {
    switch (self) {
      case PullRequestCreateAction.publish:
        return r'publish';
      case PullRequestCreateAction.draft:
        return r'draft';
    }
  }
}

extension PullRequestCreateActionMapperExtension on PullRequestCreateAction {
  String toValue() {
    PullRequestCreateActionMapper.ensureInitialized();
    return MapperContainer.globals.toValue<PullRequestCreateAction>(this)
        as String;
  }
}

class WorkspaceKindFilterMapper extends EnumMapper<WorkspaceKindFilter> {
  WorkspaceKindFilterMapper._();

  static WorkspaceKindFilterMapper? _instance;
  static WorkspaceKindFilterMapper ensureInitialized() {
    if (_instance == null) {
      MapperContainer.globals.use(_instance = WorkspaceKindFilterMapper._());
    }
    return _instance!;
  }

  static WorkspaceKindFilter fromValue(dynamic value) {
    ensureInitialized();
    return MapperContainer.globals.fromValue(value);
  }

  @override
  WorkspaceKindFilter decode(dynamic value) {
    switch (value) {
      case r'all':
        return WorkspaceKindFilter.all;
      case r'defaultOnly':
        return WorkspaceKindFilter.defaultOnly;
      case r'nonDefaultOnly':
        return WorkspaceKindFilter.nonDefaultOnly;
      default:
        throw MapperException.unknownEnumValue(value);
    }
  }

  @override
  dynamic encode(WorkspaceKindFilter self) {
    switch (self) {
      case WorkspaceKindFilter.all:
        return r'all';
      case WorkspaceKindFilter.defaultOnly:
        return r'defaultOnly';
      case WorkspaceKindFilter.nonDefaultOnly:
        return r'nonDefaultOnly';
    }
  }
}

extension WorkspaceKindFilterMapperExtension on WorkspaceKindFilter {
  String toValue() {
    WorkspaceKindFilterMapper.ensureInitialized();
    return MapperContainer.globals.toValue<WorkspaceKindFilter>(this) as String;
  }
}

class WorkbenchViewPrefsMapper extends ClassMapperBase<WorkbenchViewPrefs> {
  WorkbenchViewPrefsMapper._();

  static WorkbenchViewPrefsMapper? _instance;
  static WorkbenchViewPrefsMapper ensureInitialized() {
    if (_instance == null) {
      MapperContainer.globals.use(_instance = WorkbenchViewPrefsMapper._());
      WorkbenchSortByMapper.ensureInitialized();
      WorkbenchGroupByMapper.ensureInitialized();
      WorkbenchContextPanelTabMapper.ensureInitialized();
      WorkspaceExplorerModeMapper.ensureInitialized();
      GitDiffViewModeMapper.ensureInitialized();
      GitDiffGroupModeMapper.ensureInitialized();
      GitDiffContentModeMapper.ensureInitialized();
      GitDiffPresentationModeMapper.ensureInitialized();
      PullRequestCreateActionMapper.ensureInitialized();
      WorkspaceKindFilterMapper.ensureInitialized();
    }
    return _instance!;
  }

  @override
  final String id = 'WorkbenchViewPrefs';

  static WorkbenchSortBy _$sectionSort(WorkbenchViewPrefs v) => v.sectionSort;
  static const Field<WorkbenchViewPrefs, WorkbenchSortBy> _f$sectionSort =
      Field('sectionSort', _$sectionSort, opt: true, def: WorkbenchSortBy.name);
  static Set<String> _$collapsedSectionIds(WorkbenchViewPrefs v) =>
      v.collapsedSectionIds;
  static const Field<WorkbenchViewPrefs, Set<String>> _f$collapsedSectionIds =
      Field(
        'collapsedSectionIds',
        _$collapsedSectionIds,
        opt: true,
        def: const <String>{},
      );
  static bool _$othersSectionCollapsed(WorkbenchViewPrefs v) =>
      v.othersSectionCollapsed;
  static const Field<WorkbenchViewPrefs, bool> _f$othersSectionCollapsed =
      Field(
        'othersSectionCollapsed',
        _$othersSectionCollapsed,
        opt: true,
        def: false,
      );
  static WorkbenchGroupBy _$groupBy(WorkbenchViewPrefs v) => v.groupBy;
  static const Field<WorkbenchViewPrefs, WorkbenchGroupBy> _f$groupBy = Field(
    'groupBy',
    _$groupBy,
  );
  static WorkbenchSortBy _$projectSort(WorkbenchViewPrefs v) => v.projectSort;
  static const Field<WorkbenchViewPrefs, WorkbenchSortBy> _f$projectSort =
      Field('projectSort', _$projectSort);
  static WorkbenchSortBy _$workspaceSort(WorkbenchViewPrefs v) =>
      v.workspaceSort;
  static const Field<WorkbenchViewPrefs, WorkbenchSortBy> _f$workspaceSort =
      Field('workspaceSort', _$workspaceSort);
  static List<String> _$projectOrder(WorkbenchViewPrefs v) => v.projectOrder;
  static const Field<WorkbenchViewPrefs, List<String>> _f$projectOrder = Field(
    'projectOrder',
    _$projectOrder,
    opt: true,
    def: const <String>[],
  );
  static List<String> _$workspaceOrder(WorkbenchViewPrefs v) =>
      v.workspaceOrder;
  static const Field<WorkbenchViewPrefs, List<String>> _f$workspaceOrder =
      Field(
        'workspaceOrder',
        _$workspaceOrder,
        opt: true,
        def: const <String>[],
      );
  static Set<String> _$selectedProjectIds(WorkbenchViewPrefs v) =>
      v.selectedProjectIds;
  static const Field<WorkbenchViewPrefs, Set<String>> _f$selectedProjectIds =
      Field('selectedProjectIds', _$selectedProjectIds);
  static Set<String> _$collapsedProjectIds(WorkbenchViewPrefs v) =>
      v.collapsedProjectIds;
  static const Field<WorkbenchViewPrefs, Set<String>> _f$collapsedProjectIds =
      Field('collapsedProjectIds', _$collapsedProjectIds);
  static Set<String> _$expandedWorkspaceIds(WorkbenchViewPrefs v) =>
      v.expandedWorkspaceIds;
  static const Field<WorkbenchViewPrefs, Set<String>> _f$expandedWorkspaceIds =
      Field('expandedWorkspaceIds', _$expandedWorkspaceIds);
  static Set<String> _$selectedTagIds(WorkbenchViewPrefs v) => v.selectedTagIds;
  static const Field<WorkbenchViewPrefs, Set<String>> _f$selectedTagIds = Field(
    'selectedTagIds',
    _$selectedTagIds,
    opt: true,
    def: const <String>{},
  );
  static Set<String> _$collapsedParentWorkspaceIds(WorkbenchViewPrefs v) =>
      v.collapsedParentWorkspaceIds;
  static const Field<WorkbenchViewPrefs, Set<String>>
  _f$collapsedParentWorkspaceIds = Field(
    'collapsedParentWorkspaceIds',
    _$collapsedParentWorkspaceIds,
    opt: true,
    def: const <String>{},
  );
  static bool _$pinnedSectionCollapsed(WorkbenchViewPrefs v) =>
      v.pinnedSectionCollapsed;
  static const Field<WorkbenchViewPrefs, bool> _f$pinnedSectionCollapsed =
      Field(
        'pinnedSectionCollapsed',
        _$pinnedSectionCollapsed,
        opt: true,
        def: false,
      );
  static bool _$allSectionCollapsed(WorkbenchViewPrefs v) =>
      v.allSectionCollapsed;
  static const Field<WorkbenchViewPrefs, bool> _f$allSectionCollapsed = Field(
    'allSectionCollapsed',
    _$allSectionCollapsed,
    opt: true,
    def: false,
  );
  static bool _$showPinnedWorkspacesBelow(WorkbenchViewPrefs v) =>
      v.showPinnedWorkspacesBelow;
  static const Field<WorkbenchViewPrefs, bool> _f$showPinnedWorkspacesBelow =
      Field(
        'showPinnedWorkspacesBelow',
        _$showPinnedWorkspacesBelow,
        opt: true,
        def: true,
      );
  static Map<String, String> _$sourceControlRootByWorkspaceId(
    WorkbenchViewPrefs v,
  ) => v.sourceControlRootByWorkspaceId;
  static const Field<WorkbenchViewPrefs, Map<String, String>>
  _f$sourceControlRootByWorkspaceId = Field(
    'sourceControlRootByWorkspaceId',
    _$sourceControlRootByWorkspaceId,
    opt: true,
    def: const <String, String>{},
  );
  static Map<String, Set<String>> _$favoriteBranchesByRepository(
    WorkbenchViewPrefs v,
  ) => v.favoriteBranchesByRepository;
  static const Field<WorkbenchViewPrefs, Map<String, Set<String>>>
  _f$favoriteBranchesByRepository = Field(
    'favoriteBranchesByRepository',
    _$favoriteBranchesByRepository,
    opt: true,
    def: const <String, Set<String>>{},
  );
  static bool _$rightSidebarVisible(WorkbenchViewPrefs v) =>
      v.rightSidebarVisible;
  static const Field<WorkbenchViewPrefs, bool> _f$rightSidebarVisible = Field(
    'rightSidebarVisible',
    _$rightSidebarVisible,
    opt: true,
    def: true,
  );
  static double _$rightSidebarWidth(WorkbenchViewPrefs v) =>
      v.rightSidebarWidth;
  static const Field<WorkbenchViewPrefs, double> _f$rightSidebarWidth = Field(
    'rightSidebarWidth',
    _$rightSidebarWidth,
    opt: true,
    def: 280,
  );
  static double _$sidebarWidth(WorkbenchViewPrefs v) => v.sidebarWidth;
  static const Field<WorkbenchViewPrefs, double> _f$sidebarWidth = Field(
    'sidebarWidth',
    _$sidebarWidth,
    opt: true,
    def: AleraTokens.sidebarDefaultWidth,
  );
  static WorkbenchContextPanelTab _$activeContextPanelTab(
    WorkbenchViewPrefs v,
  ) => v.activeContextPanelTab;
  static const Field<WorkbenchViewPrefs, WorkbenchContextPanelTab>
  _f$activeContextPanelTab = Field(
    'activeContextPanelTab',
    _$activeContextPanelTab,
    opt: true,
    def: WorkbenchContextPanelTab.explorer,
  );
  static WorkspaceExplorerMode _$explorerMode(WorkbenchViewPrefs v) =>
      v.explorerMode;
  static const Field<WorkbenchViewPrefs, WorkspaceExplorerMode>
  _f$explorerMode = Field(
    'explorerMode',
    _$explorerMode,
    opt: true,
    def: WorkspaceExplorerMode.hideIgnored,
  );
  static bool _$showHiddenFiles(WorkbenchViewPrefs v) => v.showHiddenFiles;
  static const Field<WorkbenchViewPrefs, bool> _f$showHiddenFiles = Field(
    'showHiddenFiles',
    _$showHiddenFiles,
    opt: true,
    def: false,
  );
  static bool _$quickOpenIncludeGitignored(WorkbenchViewPrefs v) =>
      v.quickOpenIncludeGitignored;
  static const Field<WorkbenchViewPrefs, bool> _f$quickOpenIncludeGitignored =
      Field(
        'quickOpenIncludeGitignored',
        _$quickOpenIncludeGitignored,
        opt: true,
        def: false,
      );
  static GitDiffViewMode _$gitDiffViewMode(WorkbenchViewPrefs v) =>
      v.gitDiffViewMode;
  static const Field<WorkbenchViewPrefs, GitDiffViewMode> _f$gitDiffViewMode =
      Field(
        'gitDiffViewMode',
        _$gitDiffViewMode,
        opt: true,
        def: GitDiffViewMode.tree,
      );
  static GitDiffGroupMode _$gitDiffGroupMode(WorkbenchViewPrefs v) =>
      v.gitDiffGroupMode;
  static const Field<WorkbenchViewPrefs, GitDiffGroupMode> _f$gitDiffGroupMode =
      Field(
        'gitDiffGroupMode',
        _$gitDiffGroupMode,
        opt: true,
        def: GitDiffGroupMode.byArea,
      );
  static GitDiffContentMode _$gitDiffContentMode(WorkbenchViewPrefs v) =>
      v.gitDiffContentMode;
  static const Field<WorkbenchViewPrefs, GitDiffContentMode>
  _f$gitDiffContentMode = Field(
    'gitDiffContentMode',
    _$gitDiffContentMode,
    opt: true,
    def: GitDiffContentMode.fullFile,
  );
  static GitDiffPresentationMode _$gitDiffPresentationMode(
    WorkbenchViewPrefs v,
  ) => v.gitDiffPresentationMode;
  static const Field<WorkbenchViewPrefs, GitDiffPresentationMode>
  _f$gitDiffPresentationMode = Field(
    'gitDiffPresentationMode',
    _$gitDiffPresentationMode,
    opt: true,
    def: GitDiffPresentationMode.unified,
  );
  static bool _$gitDiffWordWrap(WorkbenchViewPrefs v) => v.gitDiffWordWrap;
  static const Field<WorkbenchViewPrefs, bool> _f$gitDiffWordWrap = Field(
    'gitDiffWordWrap',
    _$gitDiffWordWrap,
    opt: true,
    def: false,
  );
  static String _$gitDiffWhitespaceMode(WorkbenchViewPrefs v) =>
      v.gitDiffWhitespaceMode;
  static const Field<WorkbenchViewPrefs, String> _f$gitDiffWhitespaceMode =
      Field(
        'gitDiffWhitespaceMode',
        _$gitDiffWhitespaceMode,
        opt: true,
        def: 'normal',
      );
  static PullRequestCreateAction _$pullRequestCreateAction(
    WorkbenchViewPrefs v,
  ) => v.pullRequestCreateAction;
  static const Field<WorkbenchViewPrefs, PullRequestCreateAction>
  _f$pullRequestCreateAction = Field(
    'pullRequestCreateAction',
    _$pullRequestCreateAction,
    opt: true,
    def: PullRequestCreateAction.publish,
  );
  static WorkspaceKindFilter _$workspaceKindFilter(WorkbenchViewPrefs v) =>
      v.workspaceKindFilter;
  static const Field<WorkbenchViewPrefs, WorkspaceKindFilter>
  _f$workspaceKindFilter = Field(
    'workspaceKindFilter',
    _$workspaceKindFilter,
    opt: true,
    def: WorkspaceKindFilter.all,
  );
  static bool _$showActiveWorkspacesOnly(WorkbenchViewPrefs v) =>
      v.showActiveWorkspacesOnly;
  static const Field<WorkbenchViewPrefs, bool> _f$showActiveWorkspacesOnly =
      Field(
        'showActiveWorkspacesOnly',
        _$showActiveWorkspacesOnly,
        opt: true,
        def: false,
      );
  static bool _$showAgentsAsList(WorkbenchViewPrefs v) => v.showAgentsAsList;
  static const Field<WorkbenchViewPrefs, bool> _f$showAgentsAsList = Field(
    'showAgentsAsList',
    _$showAgentsAsList,
    opt: true,
    def: false,
  );

  @override
  final MappableFields<WorkbenchViewPrefs> fields = const {
    #sectionSort: _f$sectionSort,
    #collapsedSectionIds: _f$collapsedSectionIds,
    #othersSectionCollapsed: _f$othersSectionCollapsed,
    #groupBy: _f$groupBy,
    #projectSort: _f$projectSort,
    #workspaceSort: _f$workspaceSort,
    #projectOrder: _f$projectOrder,
    #workspaceOrder: _f$workspaceOrder,
    #selectedProjectIds: _f$selectedProjectIds,
    #collapsedProjectIds: _f$collapsedProjectIds,
    #expandedWorkspaceIds: _f$expandedWorkspaceIds,
    #selectedTagIds: _f$selectedTagIds,
    #collapsedParentWorkspaceIds: _f$collapsedParentWorkspaceIds,
    #pinnedSectionCollapsed: _f$pinnedSectionCollapsed,
    #allSectionCollapsed: _f$allSectionCollapsed,
    #showPinnedWorkspacesBelow: _f$showPinnedWorkspacesBelow,
    #sourceControlRootByWorkspaceId: _f$sourceControlRootByWorkspaceId,
    #favoriteBranchesByRepository: _f$favoriteBranchesByRepository,
    #rightSidebarVisible: _f$rightSidebarVisible,
    #rightSidebarWidth: _f$rightSidebarWidth,
    #sidebarWidth: _f$sidebarWidth,
    #activeContextPanelTab: _f$activeContextPanelTab,
    #explorerMode: _f$explorerMode,
    #showHiddenFiles: _f$showHiddenFiles,
    #quickOpenIncludeGitignored: _f$quickOpenIncludeGitignored,
    #gitDiffViewMode: _f$gitDiffViewMode,
    #gitDiffGroupMode: _f$gitDiffGroupMode,
    #gitDiffContentMode: _f$gitDiffContentMode,
    #gitDiffPresentationMode: _f$gitDiffPresentationMode,
    #gitDiffWordWrap: _f$gitDiffWordWrap,
    #gitDiffWhitespaceMode: _f$gitDiffWhitespaceMode,
    #pullRequestCreateAction: _f$pullRequestCreateAction,
    #workspaceKindFilter: _f$workspaceKindFilter,
    #showActiveWorkspacesOnly: _f$showActiveWorkspacesOnly,
    #showAgentsAsList: _f$showAgentsAsList,
  };

  @override
  final MappingHook hook = const WorkbenchViewPrefsDecodeHook();
  static WorkbenchViewPrefs _instantiate(DecodingData data) {
    return WorkbenchViewPrefs(
      sectionSort: data.dec(_f$sectionSort),
      collapsedSectionIds: data.dec(_f$collapsedSectionIds),
      othersSectionCollapsed: data.dec(_f$othersSectionCollapsed),
      groupBy: data.dec(_f$groupBy),
      projectSort: data.dec(_f$projectSort),
      workspaceSort: data.dec(_f$workspaceSort),
      projectOrder: data.dec(_f$projectOrder),
      workspaceOrder: data.dec(_f$workspaceOrder),
      selectedProjectIds: data.dec(_f$selectedProjectIds),
      collapsedProjectIds: data.dec(_f$collapsedProjectIds),
      expandedWorkspaceIds: data.dec(_f$expandedWorkspaceIds),
      selectedTagIds: data.dec(_f$selectedTagIds),
      collapsedParentWorkspaceIds: data.dec(_f$collapsedParentWorkspaceIds),
      pinnedSectionCollapsed: data.dec(_f$pinnedSectionCollapsed),
      allSectionCollapsed: data.dec(_f$allSectionCollapsed),
      showPinnedWorkspacesBelow: data.dec(_f$showPinnedWorkspacesBelow),
      sourceControlRootByWorkspaceId: data.dec(
        _f$sourceControlRootByWorkspaceId,
      ),
      favoriteBranchesByRepository: data.dec(_f$favoriteBranchesByRepository),
      rightSidebarVisible: data.dec(_f$rightSidebarVisible),
      rightSidebarWidth: data.dec(_f$rightSidebarWidth),
      sidebarWidth: data.dec(_f$sidebarWidth),
      activeContextPanelTab: data.dec(_f$activeContextPanelTab),
      explorerMode: data.dec(_f$explorerMode),
      showHiddenFiles: data.dec(_f$showHiddenFiles),
      quickOpenIncludeGitignored: data.dec(_f$quickOpenIncludeGitignored),
      gitDiffViewMode: data.dec(_f$gitDiffViewMode),
      gitDiffGroupMode: data.dec(_f$gitDiffGroupMode),
      gitDiffContentMode: data.dec(_f$gitDiffContentMode),
      gitDiffPresentationMode: data.dec(_f$gitDiffPresentationMode),
      gitDiffWordWrap: data.dec(_f$gitDiffWordWrap),
      gitDiffWhitespaceMode: data.dec(_f$gitDiffWhitespaceMode),
      pullRequestCreateAction: data.dec(_f$pullRequestCreateAction),
      workspaceKindFilter: data.dec(_f$workspaceKindFilter),
      showActiveWorkspacesOnly: data.dec(_f$showActiveWorkspacesOnly),
      showAgentsAsList: data.dec(_f$showAgentsAsList),
    );
  }

  @override
  final Function instantiate = _instantiate;

  static WorkbenchViewPrefs fromMap(Map<String, dynamic> map) {
    return ensureInitialized().decodeMap<WorkbenchViewPrefs>(map);
  }

  static WorkbenchViewPrefs fromJson(String json) {
    return ensureInitialized().decodeJson<WorkbenchViewPrefs>(json);
  }
}

mixin WorkbenchViewPrefsMappable {
  String toJson() {
    return WorkbenchViewPrefsMapper.ensureInitialized()
        .encodeJson<WorkbenchViewPrefs>(this as WorkbenchViewPrefs);
  }

  Map<String, dynamic> toMap() {
    return WorkbenchViewPrefsMapper.ensureInitialized()
        .encodeMap<WorkbenchViewPrefs>(this as WorkbenchViewPrefs);
  }

  WorkbenchViewPrefsCopyWith<
    WorkbenchViewPrefs,
    WorkbenchViewPrefs,
    WorkbenchViewPrefs
  >
  get copyWith =>
      _WorkbenchViewPrefsCopyWithImpl<WorkbenchViewPrefs, WorkbenchViewPrefs>(
        this as WorkbenchViewPrefs,
        $identity,
        $identity,
      );
  @override
  String toString() {
    return WorkbenchViewPrefsMapper.ensureInitialized().stringifyValue(
      this as WorkbenchViewPrefs,
    );
  }

  @override
  bool operator ==(Object other) {
    return WorkbenchViewPrefsMapper.ensureInitialized().equalsValue(
      this as WorkbenchViewPrefs,
      other,
    );
  }

  @override
  int get hashCode {
    return WorkbenchViewPrefsMapper.ensureInitialized().hashValue(
      this as WorkbenchViewPrefs,
    );
  }
}

extension WorkbenchViewPrefsValueCopy<$R, $Out>
    on ObjectCopyWith<$R, WorkbenchViewPrefs, $Out> {
  WorkbenchViewPrefsCopyWith<$R, WorkbenchViewPrefs, $Out>
  get $asWorkbenchViewPrefs => $base.as(
    (v, t, t2) => _WorkbenchViewPrefsCopyWithImpl<$R, $Out>(v, t, t2),
  );
}

abstract class WorkbenchViewPrefsCopyWith<
  $R,
  $In extends WorkbenchViewPrefs,
  $Out
>
    implements ClassCopyWith<$R, $In, $Out> {
  ListCopyWith<$R, String, ObjectCopyWith<$R, String, String>> get projectOrder;
  ListCopyWith<$R, String, ObjectCopyWith<$R, String, String>>
  get workspaceOrder;
  MapCopyWith<$R, String, String, ObjectCopyWith<$R, String, String>>
  get sourceControlRootByWorkspaceId;
  MapCopyWith<
    $R,
    String,
    Set<String>,
    ObjectCopyWith<$R, Set<String>, Set<String>>
  >
  get favoriteBranchesByRepository;
  $R call({
    WorkbenchSortBy? sectionSort,
    Set<String>? collapsedSectionIds,
    bool? othersSectionCollapsed,
    WorkbenchGroupBy? groupBy,
    WorkbenchSortBy? projectSort,
    WorkbenchSortBy? workspaceSort,
    List<String>? projectOrder,
    List<String>? workspaceOrder,
    Set<String>? selectedProjectIds,
    Set<String>? collapsedProjectIds,
    Set<String>? expandedWorkspaceIds,
    Set<String>? selectedTagIds,
    Set<String>? collapsedParentWorkspaceIds,
    bool? pinnedSectionCollapsed,
    bool? allSectionCollapsed,
    bool? showPinnedWorkspacesBelow,
    Map<String, String>? sourceControlRootByWorkspaceId,
    Map<String, Set<String>>? favoriteBranchesByRepository,
    bool? rightSidebarVisible,
    double? rightSidebarWidth,
    double? sidebarWidth,
    WorkbenchContextPanelTab? activeContextPanelTab,
    WorkspaceExplorerMode? explorerMode,
    bool? showHiddenFiles,
    bool? quickOpenIncludeGitignored,
    GitDiffViewMode? gitDiffViewMode,
    GitDiffGroupMode? gitDiffGroupMode,
    GitDiffContentMode? gitDiffContentMode,
    GitDiffPresentationMode? gitDiffPresentationMode,
    bool? gitDiffWordWrap,
    String? gitDiffWhitespaceMode,
    PullRequestCreateAction? pullRequestCreateAction,
    WorkspaceKindFilter? workspaceKindFilter,
    bool? showActiveWorkspacesOnly,
    bool? showAgentsAsList,
  });
  WorkbenchViewPrefsCopyWith<$R2, $In, $Out2> $chain<$R2, $Out2>(
    Then<$Out2, $R2> t,
  );
}

class _WorkbenchViewPrefsCopyWithImpl<$R, $Out>
    extends ClassCopyWithBase<$R, WorkbenchViewPrefs, $Out>
    implements WorkbenchViewPrefsCopyWith<$R, WorkbenchViewPrefs, $Out> {
  _WorkbenchViewPrefsCopyWithImpl(super.value, super.then, super.then2);

  @override
  late final ClassMapperBase<WorkbenchViewPrefs> $mapper =
      WorkbenchViewPrefsMapper.ensureInitialized();
  @override
  ListCopyWith<$R, String, ObjectCopyWith<$R, String, String>>
  get projectOrder => ListCopyWith(
    $value.projectOrder,
    (v, t) => ObjectCopyWith(v, $identity, t),
    (v) => call(projectOrder: v),
  );
  @override
  ListCopyWith<$R, String, ObjectCopyWith<$R, String, String>>
  get workspaceOrder => ListCopyWith(
    $value.workspaceOrder,
    (v, t) => ObjectCopyWith(v, $identity, t),
    (v) => call(workspaceOrder: v),
  );
  @override
  MapCopyWith<$R, String, String, ObjectCopyWith<$R, String, String>>
  get sourceControlRootByWorkspaceId => MapCopyWith(
    $value.sourceControlRootByWorkspaceId,
    (v, t) => ObjectCopyWith(v, $identity, t),
    (v) => call(sourceControlRootByWorkspaceId: v),
  );
  @override
  MapCopyWith<
    $R,
    String,
    Set<String>,
    ObjectCopyWith<$R, Set<String>, Set<String>>
  >
  get favoriteBranchesByRepository => MapCopyWith(
    $value.favoriteBranchesByRepository,
    (v, t) => ObjectCopyWith(v, $identity, t),
    (v) => call(favoriteBranchesByRepository: v),
  );
  @override
  $R call({
    WorkbenchSortBy? sectionSort,
    Set<String>? collapsedSectionIds,
    bool? othersSectionCollapsed,
    WorkbenchGroupBy? groupBy,
    WorkbenchSortBy? projectSort,
    WorkbenchSortBy? workspaceSort,
    List<String>? projectOrder,
    List<String>? workspaceOrder,
    Set<String>? selectedProjectIds,
    Set<String>? collapsedProjectIds,
    Set<String>? expandedWorkspaceIds,
    Set<String>? selectedTagIds,
    Set<String>? collapsedParentWorkspaceIds,
    bool? pinnedSectionCollapsed,
    bool? allSectionCollapsed,
    bool? showPinnedWorkspacesBelow,
    Map<String, String>? sourceControlRootByWorkspaceId,
    Map<String, Set<String>>? favoriteBranchesByRepository,
    bool? rightSidebarVisible,
    double? rightSidebarWidth,
    double? sidebarWidth,
    WorkbenchContextPanelTab? activeContextPanelTab,
    WorkspaceExplorerMode? explorerMode,
    bool? showHiddenFiles,
    bool? quickOpenIncludeGitignored,
    GitDiffViewMode? gitDiffViewMode,
    GitDiffGroupMode? gitDiffGroupMode,
    GitDiffContentMode? gitDiffContentMode,
    GitDiffPresentationMode? gitDiffPresentationMode,
    bool? gitDiffWordWrap,
    String? gitDiffWhitespaceMode,
    PullRequestCreateAction? pullRequestCreateAction,
    WorkspaceKindFilter? workspaceKindFilter,
    bool? showActiveWorkspacesOnly,
    bool? showAgentsAsList,
  }) => $apply(
    FieldCopyWithData({
      if (sectionSort != null) #sectionSort: sectionSort,
      if (collapsedSectionIds != null)
        #collapsedSectionIds: collapsedSectionIds,
      if (othersSectionCollapsed != null)
        #othersSectionCollapsed: othersSectionCollapsed,
      if (groupBy != null) #groupBy: groupBy,
      if (projectSort != null) #projectSort: projectSort,
      if (workspaceSort != null) #workspaceSort: workspaceSort,
      if (projectOrder != null) #projectOrder: projectOrder,
      if (workspaceOrder != null) #workspaceOrder: workspaceOrder,
      if (selectedProjectIds != null) #selectedProjectIds: selectedProjectIds,
      if (collapsedProjectIds != null)
        #collapsedProjectIds: collapsedProjectIds,
      if (expandedWorkspaceIds != null)
        #expandedWorkspaceIds: expandedWorkspaceIds,
      if (selectedTagIds != null) #selectedTagIds: selectedTagIds,
      if (collapsedParentWorkspaceIds != null)
        #collapsedParentWorkspaceIds: collapsedParentWorkspaceIds,
      if (pinnedSectionCollapsed != null)
        #pinnedSectionCollapsed: pinnedSectionCollapsed,
      if (allSectionCollapsed != null)
        #allSectionCollapsed: allSectionCollapsed,
      if (showPinnedWorkspacesBelow != null)
        #showPinnedWorkspacesBelow: showPinnedWorkspacesBelow,
      if (sourceControlRootByWorkspaceId != null)
        #sourceControlRootByWorkspaceId: sourceControlRootByWorkspaceId,
      if (favoriteBranchesByRepository != null)
        #favoriteBranchesByRepository: favoriteBranchesByRepository,
      if (rightSidebarVisible != null)
        #rightSidebarVisible: rightSidebarVisible,
      if (rightSidebarWidth != null) #rightSidebarWidth: rightSidebarWidth,
      if (sidebarWidth != null) #sidebarWidth: sidebarWidth,
      if (activeContextPanelTab != null)
        #activeContextPanelTab: activeContextPanelTab,
      if (explorerMode != null) #explorerMode: explorerMode,
      if (showHiddenFiles != null) #showHiddenFiles: showHiddenFiles,
      if (quickOpenIncludeGitignored != null)
        #quickOpenIncludeGitignored: quickOpenIncludeGitignored,
      if (gitDiffViewMode != null) #gitDiffViewMode: gitDiffViewMode,
      if (gitDiffGroupMode != null) #gitDiffGroupMode: gitDiffGroupMode,
      if (gitDiffContentMode != null) #gitDiffContentMode: gitDiffContentMode,
      if (gitDiffPresentationMode != null)
        #gitDiffPresentationMode: gitDiffPresentationMode,
      if (gitDiffWordWrap != null) #gitDiffWordWrap: gitDiffWordWrap,
      if (gitDiffWhitespaceMode != null)
        #gitDiffWhitespaceMode: gitDiffWhitespaceMode,
      if (pullRequestCreateAction != null)
        #pullRequestCreateAction: pullRequestCreateAction,
      if (workspaceKindFilter != null)
        #workspaceKindFilter: workspaceKindFilter,
      if (showActiveWorkspacesOnly != null)
        #showActiveWorkspacesOnly: showActiveWorkspacesOnly,
      if (showAgentsAsList != null) #showAgentsAsList: showAgentsAsList,
    }),
  );
  @override
  WorkbenchViewPrefs $make(CopyWithData data) => WorkbenchViewPrefs(
    sectionSort: data.get(#sectionSort, or: $value.sectionSort),
    collapsedSectionIds: data.get(
      #collapsedSectionIds,
      or: $value.collapsedSectionIds,
    ),
    othersSectionCollapsed: data.get(
      #othersSectionCollapsed,
      or: $value.othersSectionCollapsed,
    ),
    groupBy: data.get(#groupBy, or: $value.groupBy),
    projectSort: data.get(#projectSort, or: $value.projectSort),
    workspaceSort: data.get(#workspaceSort, or: $value.workspaceSort),
    projectOrder: data.get(#projectOrder, or: $value.projectOrder),
    workspaceOrder: data.get(#workspaceOrder, or: $value.workspaceOrder),
    selectedProjectIds: data.get(
      #selectedProjectIds,
      or: $value.selectedProjectIds,
    ),
    collapsedProjectIds: data.get(
      #collapsedProjectIds,
      or: $value.collapsedProjectIds,
    ),
    expandedWorkspaceIds: data.get(
      #expandedWorkspaceIds,
      or: $value.expandedWorkspaceIds,
    ),
    selectedTagIds: data.get(#selectedTagIds, or: $value.selectedTagIds),
    collapsedParentWorkspaceIds: data.get(
      #collapsedParentWorkspaceIds,
      or: $value.collapsedParentWorkspaceIds,
    ),
    pinnedSectionCollapsed: data.get(
      #pinnedSectionCollapsed,
      or: $value.pinnedSectionCollapsed,
    ),
    allSectionCollapsed: data.get(
      #allSectionCollapsed,
      or: $value.allSectionCollapsed,
    ),
    showPinnedWorkspacesBelow: data.get(
      #showPinnedWorkspacesBelow,
      or: $value.showPinnedWorkspacesBelow,
    ),
    sourceControlRootByWorkspaceId: data.get(
      #sourceControlRootByWorkspaceId,
      or: $value.sourceControlRootByWorkspaceId,
    ),
    favoriteBranchesByRepository: data.get(
      #favoriteBranchesByRepository,
      or: $value.favoriteBranchesByRepository,
    ),
    rightSidebarVisible: data.get(
      #rightSidebarVisible,
      or: $value.rightSidebarVisible,
    ),
    rightSidebarWidth: data.get(
      #rightSidebarWidth,
      or: $value.rightSidebarWidth,
    ),
    sidebarWidth: data.get(#sidebarWidth, or: $value.sidebarWidth),
    activeContextPanelTab: data.get(
      #activeContextPanelTab,
      or: $value.activeContextPanelTab,
    ),
    explorerMode: data.get(#explorerMode, or: $value.explorerMode),
    showHiddenFiles: data.get(#showHiddenFiles, or: $value.showHiddenFiles),
    quickOpenIncludeGitignored: data.get(
      #quickOpenIncludeGitignored,
      or: $value.quickOpenIncludeGitignored,
    ),
    gitDiffViewMode: data.get(#gitDiffViewMode, or: $value.gitDiffViewMode),
    gitDiffGroupMode: data.get(#gitDiffGroupMode, or: $value.gitDiffGroupMode),
    gitDiffContentMode: data.get(
      #gitDiffContentMode,
      or: $value.gitDiffContentMode,
    ),
    gitDiffPresentationMode: data.get(
      #gitDiffPresentationMode,
      or: $value.gitDiffPresentationMode,
    ),
    gitDiffWordWrap: data.get(#gitDiffWordWrap, or: $value.gitDiffWordWrap),
    gitDiffWhitespaceMode: data.get(
      #gitDiffWhitespaceMode,
      or: $value.gitDiffWhitespaceMode,
    ),
    pullRequestCreateAction: data.get(
      #pullRequestCreateAction,
      or: $value.pullRequestCreateAction,
    ),
    workspaceKindFilter: data.get(
      #workspaceKindFilter,
      or: $value.workspaceKindFilter,
    ),
    showActiveWorkspacesOnly: data.get(
      #showActiveWorkspacesOnly,
      or: $value.showActiveWorkspacesOnly,
    ),
    showAgentsAsList: data.get(#showAgentsAsList, or: $value.showAgentsAsList),
  );

  @override
  WorkbenchViewPrefsCopyWith<$R2, WorkbenchViewPrefs, $Out2> $chain<$R2, $Out2>(
    Then<$Out2, $R2> t,
  ) => _WorkbenchViewPrefsCopyWithImpl<$R2, $Out2>($value, $cast, t);
}
