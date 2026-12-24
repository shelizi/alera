import 'package:dart_mappable/dart_mappable.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  group('WorkbenchViewPrefs', () {
    test('defaults match the documented values', () {
      expect(WorkbenchViewPrefs.defaults.groupBy, WorkbenchGroupBy.project);
      expect(WorkbenchViewPrefs.defaults.projectSort, WorkbenchSortBy.name);
      expect(WorkbenchViewPrefs.defaults.workspaceSort, WorkbenchSortBy.name);
      expect(WorkbenchViewPrefs.defaults.selectedProjectIds, isEmpty);
      expect(WorkbenchViewPrefs.defaults.collapsedProjectIds, isEmpty);
      expect(WorkbenchViewPrefs.defaults.expandedWorkspaceIds, isEmpty);
      expect(WorkbenchViewPrefs.defaults.selectedTagIds, isEmpty);
      expect(WorkbenchViewPrefs.defaults.collapsedParentWorkspaceIds, isEmpty);
      expect(WorkbenchViewPrefs.defaults.showPinnedWorkspacesBelow, isTrue);
      expect(WorkbenchViewPrefs.defaults.showActiveWorkspacesOnly, isFalse);
      expect(WorkbenchViewPrefs.defaults.showAgentsAsList, isFalse);
      expect(
        WorkbenchViewPrefs.defaults.sourceControlRootByWorkspaceId,
        isEmpty,
      );
      expect(WorkbenchViewPrefs.defaults.rightSidebarVisible, isTrue);
      expect(WorkbenchViewPrefs.defaults.rightSidebarWidth, 280);
      expect(
        WorkbenchViewPrefs.defaults.sidebarWidth,
        AleraTokens.sidebarDefaultWidth,
      );
      expect(
        WorkbenchViewPrefs.defaults.activeContextPanelTab,
        WorkbenchContextPanelTab.explorer,
      );
      expect(
        WorkbenchViewPrefs.defaults.explorerMode,
        WorkspaceExplorerMode.hideIgnored,
      );
      expect(WorkbenchViewPrefs.defaults.showHiddenFiles, isFalse);
      expect(WorkbenchViewPrefs.defaults.quickOpenIncludeGitignored, isFalse);
    });

    test('round-trips through json', () {
      const prefs = WorkbenchViewPrefs(
        groupBy: .none,
        projectSort: .recent,
        workspaceSort: .recent,
        selectedProjectIds: <String>{'p1', 'p2'},
        collapsedProjectIds: <String>{'p3'},
        expandedWorkspaceIds: <String>{'w1'},
        selectedTagIds: <String>{'tag-1'},
        collapsedParentWorkspaceIds: <String>{'w-parent'},
        showPinnedWorkspacesBelow: false,
        showActiveWorkspacesOnly: true,
        showAgentsAsList: true,
        sourceControlRootByWorkspaceId: <String, String>{
          'w-folder': 'packages/app',
        },
        rightSidebarVisible: false,
        rightSidebarWidth: 360,
        sidebarWidth: 360,
        activeContextPanelTab: .references,
        explorerMode: .showAll,
        showHiddenFiles: true,
        quickOpenIncludeGitignored: true,
      );
      final restored = WorkbenchViewPrefs.fromJson(
        Map<String, Object?>.from(prefs.toMap()),
      );
      expect(restored.groupBy, WorkbenchGroupBy.none);
      expect(restored.projectSort, WorkbenchSortBy.recent);
      expect(restored.workspaceSort, WorkbenchSortBy.recent);
      expect(restored.selectedProjectIds, <String>{'p1', 'p2'});
      expect(restored.collapsedProjectIds, <String>{'p3'});
      expect(restored.expandedWorkspaceIds, <String>{'w1'});
      expect(restored.selectedTagIds, <String>{'tag-1'});
      expect(restored.collapsedParentWorkspaceIds, <String>{'w-parent'});
      expect(restored.showPinnedWorkspacesBelow, isFalse);
      expect(restored.showActiveWorkspacesOnly, isTrue);
      expect(restored.showAgentsAsList, isTrue);
      expect(restored.sourceControlRootByWorkspaceId, <String, String>{
        'w-folder': 'packages/app',
      });
      expect(restored.rightSidebarVisible, isFalse);
      expect(restored.rightSidebarWidth, 360);
      expect(restored.sidebarWidth, 360);
      expect(
        restored.activeContextPanelTab,
        WorkbenchContextPanelTab.references,
      );
      expect(restored.explorerMode, WorkspaceExplorerMode.showAll);
      expect(restored.showHiddenFiles, isTrue);
      expect(restored.quickOpenIncludeGitignored, isTrue);
    });

    test('fromJson requires the current schema', () {
      expect(
        () => WorkbenchViewPrefs.fromJson(<String, Object?>{}),
        throwsA(isA<MapperException>()),
      );
    });

    test('fromJson maps retired Agent Canvas prefs to explorer', () {
      final restored = WorkbenchViewPrefs.fromJson(<String, Object?>{
        'groupBy': 'project',
        'projectSort': 'name',
        'workspaceSort': 'name',
        'selectedProjectIds': <String>[],
        'collapsedProjectIds': <String>[],
        'expandedWorkspaceIds': <String>[],
        'activeContextPanelTab': 'agentCanvas',
      });
      expect(restored.activeContextPanelTab, WorkbenchContextPanelTab.explorer);
    });

    test('fromJson rejects unknown enum names', () {
      expect(
        () => WorkbenchViewPrefs.fromJson(<String, Object?>{
          'groupBy': 'unknown',
          'projectSort': 'also-unknown',
          'workspaceSort': 'recent',
          'selectedProjectIds': <String>[],
          'collapsedProjectIds': <String>[],
          'expandedWorkspaceIds': <String>[],
        }),
        throwsA(isA<MapperException>()),
      );
    });

    test('fromJson tolerates persisted prefs without the new fields', () {
      // JSON persisted before selectedTagIds/collapsedParentWorkspaceIds and
      // the activity sort existed must keep decoding.
      final restored = WorkbenchViewPrefs.fromJson(<String, Object?>{
        'groupBy': 'project',
        'projectSort': 'name',
        'workspaceSort': 'recent',
        'selectedProjectIds': <String>['p1'],
        'collapsedProjectIds': <String>[],
        'expandedWorkspaceIds': <String>[],
      });

      expect(restored.selectedTagIds, isEmpty);
      expect(restored.collapsedParentWorkspaceIds, isEmpty);
      expect(restored.workspaceSort, WorkbenchSortBy.recent);
      expect(restored.workspaceKindFilter, WorkspaceKindFilter.all);
      expect(restored.showPinnedWorkspacesBelow, isTrue);
      expect(restored.showActiveWorkspacesOnly, isFalse);
      expect(restored.showAgentsAsList, isFalse);
      expect(restored.quickOpenIncludeGitignored, isFalse);
      expect(restored.gitDiffGroupMode, GitDiffGroupMode.byArea);
      expect(restored.gitDiffContentMode, GitDiffContentMode.fullFile);
      expect(restored.gitDiffPresentationMode, GitDiffPresentationMode.unified);
      expect(restored.gitDiffWhitespaceMode, 'normal');
    });

    test('migrates legacy side-by-side prefs to diff-only content', () {
      final restored = WorkbenchViewPrefs.fromJson(<String, Object?>{
        'groupBy': 'project',
        'projectSort': 'name',
        'workspaceSort': 'name',
        'selectedProjectIds': <String>[],
        'collapsedProjectIds': <String>[],
        'expandedWorkspaceIds': <String>[],
        'gitDiffPresentationMode': 'sideBySide',
      });

      expect(restored.gitDiffContentMode, GitDiffContentMode.diffOnly);
      expect(
        restored.gitDiffPresentationMode,
        GitDiffPresentationMode.sideBySide,
      );
    });

    test('round-trips git diff content, layout and wrap independently', () {
      final prefs = WorkbenchViewPrefs.defaults.copyWith(
        gitDiffContentMode: .diffOnly,
        gitDiffPresentationMode: .unified,
        gitDiffWordWrap: true,
      );
      final restored = WorkbenchViewPrefs.fromJson(
        Map<String, Object?>.from(prefs.toMap()),
      );

      expect(restored.gitDiffContentMode, GitDiffContentMode.diffOnly);
      expect(restored.gitDiffPresentationMode, GitDiffPresentationMode.unified);
      expect(restored.gitDiffWordWrap, isTrue);
      expect(
        restored.copyWith(gitDiffWordWrap: false).gitDiffWordWrap,
        isFalse,
      );
      expect(restored.gitDiffWhitespaceMode, 'normal');
    });
    test('round-trips the git diff presentation mode', () {
      final prefs = WorkbenchViewPrefs.defaults.copyWith(
        gitDiffPresentationMode: .sideBySide,
      );
      final restored = WorkbenchViewPrefs.fromJson(
        Map<String, Object?>.from(prefs.toMap()),
      );
      expect(
        restored.gitDiffPresentationMode,
        GitDiffPresentationMode.sideBySide,
      );
    });

    test('round-trips the git diff whitespace mode', () {
      final prefs = WorkbenchViewPrefs.defaults.copyWith(
        gitDiffWhitespaceMode: 'ignoreChanges',
      );
      final restored = WorkbenchViewPrefs.fromJson(
        Map<String, Object?>.from(prefs.toMap()),
      );
      expect(restored.gitDiffWhitespaceMode, 'ignoreChanges');
    });

    test('round-trips the git diff group mode', () {
      final prefs = WorkbenchViewPrefs.defaults.copyWith(
        gitDiffGroupMode: .unified,
      );
      final restored = WorkbenchViewPrefs.fromJson(
        Map<String, Object?>.from(prefs.toMap()),
      );
      expect(restored.gitDiffGroupMode, GitDiffGroupMode.unified);
    });

    test('round-trips the workspace kind filter', () {
      final prefs = WorkbenchViewPrefs.defaults.copyWith(
        workspaceKindFilter: .nonDefaultOnly,
      );
      final restored = WorkbenchViewPrefs.fromJson(
        Map<String, Object?>.from(prefs.toMap()),
      );
      expect(restored.workspaceKindFilter, WorkspaceKindFilter.nonDefaultOnly);
    });

    test('fromJson decodes the activity sort value', () {
      final restored = WorkbenchViewPrefs.fromJson(<String, Object?>{
        'groupBy': 'project',
        'projectSort': 'activity',
        'workspaceSort': 'activity',
        'selectedProjectIds': <String>[],
        'collapsedProjectIds': <String>[],
        'expandedWorkspaceIds': <String>[],
      });

      expect(restored.projectSort, WorkbenchSortBy.activity);
      expect(restored.workspaceSort, WorkbenchSortBy.activity);
    });

    test('fromJson applies mapper conversions inside id collections', () {
      final restored = WorkbenchViewPrefs.fromJson(<String, Object?>{
        'groupBy': 'project',
        'projectSort': 'name',
        'workspaceSort': 'name',
        'selectedProjectIds': <Object?>['p1', 42],
        'collapsedProjectIds': <String>['p3'],
        'expandedWorkspaceIds': <String>['w1'],
      });

      expect(restored.selectedProjectIds, <String>{'p1', '42'});
      expect(restored.collapsedProjectIds, <String>{'p3'});
      expect(restored.expandedWorkspaceIds, <String>{'w1'});
    });

    test('copyWith updates individual fields', () {
      const prefs = WorkbenchViewPrefs.defaults;
      final updated = prefs.copyWith(
        groupBy: .none,
        selectedProjectIds: <String>{'x'},
      );
      expect(updated.groupBy, WorkbenchGroupBy.none);
      expect(updated.selectedProjectIds, <String>{'x'});
      // Untouched fields stay at the original values.
      expect(updated.projectSort, WorkbenchSortBy.name);
      expect(updated.workspaceSort, WorkbenchSortBy.name);
      expect(updated.collapsedProjectIds, isEmpty);
      expect(updated.rightSidebarVisible, isTrue);
    });
  });
}
