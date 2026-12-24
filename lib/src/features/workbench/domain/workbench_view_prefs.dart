import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:dart_mappable/dart_mappable.dart';

part 'workbench_view_prefs.mapper.dart';

@MappableEnum()
enum WorkbenchGroupBy { none, project, section }

@MappableEnum()
enum WorkbenchSortBy { name, recent, activity, manual }

@MappableEnum()
enum WorkbenchContextPanelTab {
  explorer,
  search,
  references,
  gitDiff,
  pullRequests,
  agentContext,
}

@MappableEnum()
enum WorkspaceExplorerMode { hideIgnored, showAll }

@MappableEnum()
enum GitDiffViewMode { tree, flat }

/// Whether Source Control lists files under Staged/Unstaged/Untracked headers
/// or in a single Changes section.
@MappableEnum()
enum GitDiffGroupMode { byArea, unified }

/// Whether git diff content shows only changed hunks or the complete file.
@MappableEnum()
enum GitDiffContentMode { diffOnly, fullFile }

/// Whether git diffs are laid out in one column or split side-by-side.
@MappableEnum()
enum GitDiffPresentationMode { unified, sideBySide }

/// Preferred primary action for the Checks-panel create-PR split button.
@MappableEnum()
enum PullRequestCreateAction { publish, draft }

/// Sidebar visibility filter by workspace kind: the project's main worktree
/// ("Default Workspace" in the UI) versus linked worktrees.
@MappableEnum()
enum WorkspaceKindFilter { all, defaultOnly, nonDefaultOnly }

class WorkbenchViewPrefsDecodeHook extends MappingHook {
  const WorkbenchViewPrefsDecodeHook();

  @override
  Object? beforeDecode(Object? value) {
    if (value is! Map) {
      return value;
    }
    final decoded = <String, dynamic>{
      for (final entry in value.entries) entry.key.toString(): entry.value,
    };
    var changed = false;
    if (decoded['activeContextPanelTab'] == 'agentCanvas') {
      decoded['activeContextPanelTab'] = 'explorer';
      changed = true;
    }
    if (!decoded.containsKey('gitDiffContentMode')) {
      decoded['gitDiffContentMode'] =
          decoded['gitDiffPresentationMode'] == 'sideBySide'
          ? 'diffOnly'
          : 'fullFile';
      changed = true;
    }
    return changed ? decoded : value;
  }
}

@MappableClass(hook: WorkbenchViewPrefsDecodeHook())
class const WorkbenchViewPrefs({
  this.sectionSort = WorkbenchSortBy.name,
  this.collapsedSectionIds = const <String>{},
  this.othersSectionCollapsed = false,
  required this.groupBy,
  required this.projectSort,
  required this.workspaceSort,
  this.projectOrder = const <String>[],
  this.workspaceOrder = const <String>[],
  required this.selectedProjectIds,
  required this.collapsedProjectIds,
  required this.expandedWorkspaceIds,
  this.selectedTagIds = const <String>{},
  this.collapsedParentWorkspaceIds = const <String>{},
  this.pinnedSectionCollapsed = false,
  this.allSectionCollapsed = false,
  this.showPinnedWorkspacesBelow = true,
  this.sourceControlRootByWorkspaceId = const <String, String>{},
  this.favoriteBranchesByRepository = const <String, Set<String>>{},
  this.rightSidebarVisible = true,
  this.rightSidebarWidth = 280,
  this.sidebarWidth = AleraTokens.sidebarDefaultWidth,
  this.activeContextPanelTab = WorkbenchContextPanelTab.explorer,
  this.explorerMode = WorkspaceExplorerMode.hideIgnored,
  this.showHiddenFiles = false,
  this.quickOpenIncludeGitignored = false,
  this.gitDiffViewMode = GitDiffViewMode.tree,
  this.gitDiffGroupMode = GitDiffGroupMode.byArea,
  this.gitDiffContentMode = GitDiffContentMode.fullFile,
  this.gitDiffPresentationMode = GitDiffPresentationMode.unified,
  this.gitDiffWordWrap = false,
  this.gitDiffWhitespaceMode = 'normal',
  this.pullRequestCreateAction = PullRequestCreateAction.publish,
  this.workspaceKindFilter = WorkspaceKindFilter.all,
  this.showActiveWorkspacesOnly = false,
  this.showAgentsAsList = false,
}) with WorkbenchViewPrefsMappable {
  final WorkbenchGroupBy groupBy;
  final WorkbenchSortBy sectionSort;
  final Set<String> collapsedSectionIds;
  final bool othersSectionCollapsed;
  final WorkbenchSortBy projectSort;
  final WorkbenchSortBy workspaceSort;

  /// Shared persistent order for manual Project / Worktree sorting.
  final List<String> projectOrder;
  final List<String> workspaceOrder;

  /// Projects the user has explicitly added to the visibility filter. When the
  /// set is empty the sidebar shows every project; when non-empty it shows
  /// only the listed ones (positive selection, Orca-style).
  final Set<String> selectedProjectIds;
  final Set<String> collapsedProjectIds;

  /// Workspaces whose in-card sidebar agent section is currently expanded.
  /// Activating a workspace adds it to this set so agent runs are visible by
  /// default; the per-row chevron lets the user toggle membership without
  /// changing the active selection.
  final Set<String> expandedWorkspaceIds;

  /// Tags the user has explicitly added to the visibility filter. Empty means
  /// no tag filtering; non-empty shows workspaces carrying at least one of the
  /// selected tags (OR semantics, mirroring [selectedProjectIds]).
  final Set<String> selectedTagIds;

  /// Parent workspaces whose nested children are currently hidden in the
  /// sidebar tree.
  final Set<String> collapsedParentWorkspaceIds;

  /// Whether the pinned-workspaces sidebar section is currently collapsed.
  final bool pinnedSectionCollapsed;

  /// Whether the flat "All" sidebar section (group-by-none mode) is currently
  /// collapsed.
  final bool allSectionCollapsed;

  /// Whether pinned workspaces also appear in the regular project or "All"
  /// sections below the dedicated pinned section.
  final bool showPinnedWorkspacesBelow;

  /// Folder-workspace ids mapped to the workspace-relative Git folder that
  /// should back the Source Control tab.
  final Map<String, String> sourceControlRootByWorkspaceId;
  final Map<String, Set<String>> favoriteBranchesByRepository;
  final bool rightSidebarVisible;
  final double rightSidebarWidth;

  /// Width of the left sidebar (project/workbench list panel). Persisted so
  /// the user's preferred panel size survives app restarts.
  final double sidebarWidth;

  final WorkbenchContextPanelTab activeContextPanelTab;
  final WorkspaceExplorerMode explorerMode;

  /// Whether Windows Explorer listings include items carrying the Hidden
  /// filesystem attribute. Defaults to false so hidden items stay out of the
  /// workspace tree until the user explicitly reveals them.
  final bool showHiddenFiles;

  /// Whether Quick Open indexes files excluded by Git ignore rules. This is
  /// sticky across launches so repeated searches keep the user's choice.
  final bool quickOpenIncludeGitignored;

  final GitDiffViewMode gitDiffViewMode;

  /// Whether Source Control groups files by staged state or shows one list.
  final GitDiffGroupMode gitDiffGroupMode;

  /// Whether git diff content shows only changed hunks or the complete file.
  final GitDiffContentMode gitDiffContentMode;

  /// Whether git diffs are laid out in one column or split side-by-side.
  final GitDiffPresentationMode gitDiffPresentationMode;

  /// Soft wrapping for read-only Git diff, independent of the editor.
  final bool gitDiffWordWrap;

  /// Persisted Git diff whitespace comparison policy. Stored as a stable key
  /// so the Git infrastructure enum does not leak into workbench persistence.
  final String gitDiffWhitespaceMode;

  /// Sticky create-PR split-button action (publish vs draft). App-wide and
  /// persisted with the rest of the workbench view prefs.
  final PullRequestCreateAction pullRequestCreateAction;

  /// Which workspace kinds the sidebar shows. Defaults to [WorkspaceKindFilter.all]
  /// so previously persisted prefs (missing the key) keep today's behavior.
  final WorkspaceKindFilter workspaceKindFilter;

  /// Whether the sidebar hides workspaces without an open terminal or Codex
  /// tab. Defaults to false so older persisted preferences keep showing all
  /// workspaces.
  final bool showActiveWorkspacesOnly;

  /// Whether the sidebar always lists one detailed row per agent instead of
  /// the icon strip. Local to this app, like the other layout preferences.
  final bool showAgentsAsList;

  static const WorkbenchViewPrefs defaults = WorkbenchViewPrefs(
    groupBy: .project,
    projectSort: .name,
    workspaceSort: .name,
    selectedProjectIds: <String>{},
    collapsedProjectIds: <String>{},
    expandedWorkspaceIds: <String>{},
    selectedTagIds: <String>{},
    collapsedParentWorkspaceIds: <String>{},
    pinnedSectionCollapsed: false,
    allSectionCollapsed: false,
    showPinnedWorkspacesBelow: true,
    sourceControlRootByWorkspaceId: <String, String>{},
    rightSidebarVisible: true,
    rightSidebarWidth: 280,
    sidebarWidth: AleraTokens.sidebarDefaultWidth,
    activeContextPanelTab: .explorer,
    explorerMode: .hideIgnored,
    showHiddenFiles: false,
    quickOpenIncludeGitignored: false,
    gitDiffViewMode: .tree,
    gitDiffGroupMode: .byArea,
    gitDiffContentMode: .fullFile,
    gitDiffPresentationMode: .unified,
    gitDiffWordWrap: false,
    gitDiffWhitespaceMode: 'normal',
    pullRequestCreateAction: .publish,
    workspaceKindFilter: .all,
    showActiveWorkspacesOnly: false,
    showAgentsAsList: false,
  );

  factory fromJson(Map<String, Object?> json) =>
      WorkbenchViewPrefsMapper.fromMap(Map<String, dynamic>.from(json));
}
