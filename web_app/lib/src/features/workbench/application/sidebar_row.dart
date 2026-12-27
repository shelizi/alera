import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_agents.dart';

/// One line of the sidebar. The list is flat, as the desktop's is.
sealed class const SidebarRow() {
  /// Tells the row from the others while they change places.
  String get key;
}

enum SidebarGroup { pinned, all, section, inactive, archived }

/// The header of a group that is not a project.
class const SidebarGroupRow({
  required final SidebarGroup group,
  required final String label,
  required final int count,
  required final bool collapsed,

  /// The project or section an inactive or archived group belongs to.
  final String scope = '',
  final int indent = 0,

  /// Null for the workspaces without one.
  final WorkspaceSectionSummary? section,

  /// Marks the end of the workspaces above.
  final bool divided = false,
}) extends SidebarRow {
  @override
  String get key => '${group.name}:$scope';
}

class const SidebarProjectRow({
  required final ProjectSummary project,
  required final int count,
  required final bool collapsed,
  required final Map<SidebarAgentState, int> agents,
}) extends SidebarRow {
  @override
  String get key => 'project:${project.id}';
}

class const SidebarWorkspaceRow({
  required final ProjectSummary project,
  required final WorkspaceTreeEntry entry,
  required final int indent,
  required final List<SidebarAgent> agents,
  required final bool hasTerminals,

  /// Off below a header that already names the project.
  required final bool showProject,
  required final bool pinnedCopy,
}) extends SidebarRow {
  WorkspaceSummary get workspace => entry.workspace;

  @override
  String get key =>
      'workspace:${pinnedCopy ? 'pinned' : 'all'}:'
      '${workspace.id}';
}

/// What Collapse All closes, and Expand All opens.
typedef SidebarCollapseTargets = ({
  Set<String?> sections,
  Set<String> projects,
  Set<String> parents,
  Set<String> workspaces,
});

/// [prefs] with every group in [targets] closed, or opened again.
MobileViewPrefs withSidebarCollapsed(
  MobileViewPrefs prefs,
  SidebarCollapseTargets targets, {
  required bool collapsed,
}) {
  Set<String> next(Set<String> ids, Set<String> changed) =>
      collapsed ? {...ids, ...changed} : ids.difference(changed);
  return prefs.copyWith(
    collapsedSectionIds: next(
      prefs.collapsedSectionIds,
      targets.sections.nonNulls.toSet(),
    ),
    othersSectionCollapsed: targets.sections.contains(null)
        ? collapsed
        : prefs.othersSectionCollapsed,
    collapsedProjectIds: next(prefs.collapsedProjectIds, targets.projects),
    collapsedParentWorkspaceIds: next(
      prefs.collapsedParentWorkspaceIds,
      targets.parents,
    ),
  );
}

extension SidebarCollapseTargetsState on SidebarCollapseTargets {
  bool get isEmpty =>
      sections.isEmpty &&
      projects.isEmpty &&
      parents.isEmpty &&
      workspaces.isEmpty;
}
