import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/workbench/application/workbench_listing.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_section.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:flutter_test/flutter_test.dart';

final DateTime _now = .utc(2026, 9, 1);
final DateTime _archivedAt = .utc(2026, 8, 1);

Project _project(String id) {
  return Project(
    id: id,
    name: id,
    repoPath: '/repo/$id',
    createdAt: _now,
    updatedAt: _now,
  );
}

Workspace _workspace(
  String id,
  String projectId, {
  WorkspaceKind kind = .linked,
  bool pinned = false,
  bool archived = false,
  String? sectionId,
}) {
  return Workspace(
    id: id,
    projectId: projectId,
    name: id,
    path: '/repo/$projectId/$id',
    createdAt: _now,
    updatedAt: _now,
    kind: kind,
    status: .active,
    isPinned: pinned,
    sectionId: sectionId,
    archivedAt: archived ? _archivedAt : null,
  );
}

WorkbenchState _state({
  WorkbenchViewPrefs prefs = WorkbenchViewPrefs.defaults,
}) {
  return WorkbenchState(
    projects: <Project>[_project('alera'), _project('orca')],
    workspacesByProject: <String, List<Workspace>>{
      'alera': <Workspace>[
        _workspace('alera-main', 'alera', kind: .main),
        _workspace('feature', 'alera'),
        _workspace('old-side', 'alera', archived: true),
        _workspace('pinned-old', 'alera', pinned: true, archived: true),
      ],
      'orca': <Workspace>[
        _workspace('orca-main', 'orca', kind: .main),
        _workspace('stale', 'orca', archived: true),
      ],
    },
    viewPrefs: prefs,
  );
}

List<String> _rowKeys(List<WorkbenchSidebarRow> rows) {
  return rows.map((row) => row.key).toList();
}

void main() {
  test('project grouping appends a collapsible Archived block per project', () {
    final rows = buildSidebarRows(_state());

    expect(_rowKeys(rows), <String>[
      'project:alera',
      'workspace:all:alera-main',
      'inactive:alera',
      'workspace:all:feature',
      'archived:alera',
      'workspace:all:old-side',
      'workspace:all:pinned-old',
      'project:orca',
      'workspace:all:orca-main',
      'archived:orca',
      'workspace:all:stale',
    ]);

    final headers = rows.whereType<WorkbenchArchivedHeaderRow>().toList();
    expect(headers.map((row) => row.workspaceCount), <int>[2, 1]);
    expect(headers.every((row) => row.indent == 1), isTrue);
    final archivedRows = rows
        .whereType<WorkbenchWorkspaceRow>()
        .where((row) => row.workspace.isArchived)
        .toList();
    expect(archivedRows.every((row) => row.indent == 2), isTrue);
    expect(archivedRows.every((row) => !row.showProjectChip), isTrue);

    // Archived rows keep project header counts accurate and stay out of the
    // pinned section entirely.
    expect(
      rows.whereType<WorkbenchProjectHeaderRow>().map(
        (row) => row.workspaceCount,
      ),
      <int>[2, 1],
    );
    expect(rows.whereType<WorkbenchPinnedHeaderRow>(), isEmpty);
    expect(
      rows.whereType<WorkbenchWorkspaceRow>().any((row) => row.isPinnedCopy),
      isFalse,
    );
  });

  test('section grouping emits one global Archived group after sections', () {
    final state =
        _state(
          prefs: WorkbenchViewPrefs.defaults.copyWith(
            groupBy: WorkbenchGroupBy.section,
          ),
        ).copyWith(
          sections: <WorkspaceSection>[
            WorkspaceSection(
              id: 'alpha',
              name: 'Alpha',
              createdAt: _now,
              updatedAt: _now,
            ),
          ],
          workspacesByProject: <String, List<Workspace>>{
            'alera': <Workspace>[
              _workspace(
                'alera-main',
                'alera',
                kind: .main,
                sectionId: 'alpha',
              ),
              _workspace('feature', 'alera'),
              _workspace(
                'old-side',
                'alera',
                archived: true,
                sectionId: 'alpha',
              ),
              _workspace('pinned-old', 'alera', pinned: true, archived: true),
            ],
            'orca': <Workspace>[
              _workspace('orca-main', 'orca', kind: .main),
              _workspace('stale', 'orca', archived: true),
            ],
          },
        );

    final rows = buildSidebarRows(state);
    final header = rows.whereType<WorkbenchArchivedHeaderRow>().single;
    expect(header.key, 'archived:global');
    expect(header.workspaceCount, 3);
    expect(header.indent, 0);

    final headerIndex = rows.indexOf(header);
    // The Archived group sits behind every section header.
    for (final row in rows.whereType<WorkbenchSectionHeaderRow>()) {
      expect(rows.indexOf(row), lessThan(headerIndex));
    }
    final archivedRows = rows
        .sublist(headerIndex + 1)
        .whereType<WorkbenchWorkspaceRow>()
        .toList();
    expect(archivedRows, hasLength(3));
    expect(archivedRows.every((row) => row.workspace.isArchived), isTrue);
    expect(archivedRows.every((row) => row.indent == 1), isTrue);
    expect(archivedRows.every((row) => row.showProjectChip), isTrue);
  });

  test(
    'flat grouping appends one Archived header after the workspace list',
    () {
      final prefs = WorkbenchViewPrefs.defaults.copyWith(
        groupBy: WorkbenchGroupBy.none,
      );
      final rows = buildSidebarRows(_state(prefs: prefs));

      final header = rows.whereType<WorkbenchArchivedHeaderRow>().single;
      expect(header.key, 'archived:global');
      expect(header.workspaceCount, 3);
      expect(header.indent, 0);
      expect(rows.indexOf(header), rows.length - 4);
      final archivedRows = rows
          .sublist(rows.indexOf(header) + 1)
          .whereType<WorkbenchWorkspaceRow>()
          .toList();
      expect(archivedRows.every((row) => row.indent == 0), isTrue);
      expect(archivedRows.every((row) => row.showProjectChip), isTrue);
      expect(rows.whereType<WorkbenchPinnedHeaderRow>(), isEmpty);
    },
  );

  test('archived rows stay out of counts and collapse targets', () {
    final state = _state();

    expect(countVisibleWorkspaces(state), 3);
    final targets = visibleSidebarCollapseTargets(state);
    expect(targets.workspaceIds, <String>{
      'alera-main',
      'feature',
      'orca-main',
    });
  });

  test('search still surfaces archived workspaces under the header', () {
    final state = _state().copyWith(searchQuery: 'stale');
    final rows = buildSidebarRows(state);

    expect(_rowKeys(rows), <String>[
      'project:orca',
      'archived:orca',
      'workspace:all:stale',
    ]);
    // The visible count intentionally ignores archived matches.
    expect(countVisibleWorkspaces(state), 0);
  });

  test('search reveals archived matches without changing default collapse', () {
    const collapsed = <String>{workbenchArchivedInitiallyCollapsedMarker};
    final searching = _state().copyWith(searchQuery: 'stale');
    final visible = collapseArchivedSidebarRows(
      buildSidebarRows(searching),
      archivedSidebarCollapseKeysForQuery(collapsed, searching.searchQuery),
    );
    expect(_rowKeys(visible), <String>[
      'project:orca',
      'archived:orca',
      'workspace:all:stale',
    ]);
    expect(
      archivedSidebarCollapseKeysForQuery(collapsed, '   '),
      collapsed,
      reason: 'clearing search restores the original collapsed state',
    );
  });

  test('a project with only archived workspaces still renders its header', () {
    final rows = buildSidebarRows(_state().copyWith(searchQuery: 'old-side'));

    expect(_rowKeys(rows), <String>[
      'project:alera',
      'archived:alera',
      'workspace:all:old-side',
    ]);
  });

  test('Archived defaults to collapsed and allows per-group expansion', () {
    final rows = buildSidebarRows(_state());
    final collapsedKeys = defaultCollapsedArchivedSidebarKeys(
      rows,
      const <String>{},
    );
    expect(collapsedKeys, <String>{
      'inactive:alera',
      'archived:alera',
      'archived:orca',
    });
    final hidden = collapseArchivedSidebarRows(rows, collapsedKeys);
    expect(
      hidden.whereType<WorkbenchWorkspaceRow>().any(
        (row) => row.workspace.isArchived,
      ),
      isFalse,
    );

    final expandedKeys = defaultCollapsedArchivedSidebarKeys(
      rows,
      const <String>{'archived:alera'},
    );
    expect(expandedKeys, <String>{'inactive:alera', 'archived:orca'});
    final visible = collapseArchivedSidebarRows(rows, expandedKeys);
    expect(
      visible
          .whereType<WorkbenchWorkspaceRow>()
          .where((row) => row.workspace.isArchived)
          .map((row) => row.workspace.id),
      <String>['old-side', 'pinned-old'],
    );
  });
  test('Archived starts hidden and one scope can expand', () {
    final rows = buildSidebarRows(_state());
    final initial = collapseArchivedSidebarRows(rows, const <String>{
      workbenchArchivedInitiallyCollapsedMarker,
    });
    expect(_rowKeys(initial), <String>[
      'project:alera',
      'workspace:all:alera-main',
      'inactive:alera',
      'archived:alera',
      'project:orca',
      'workspace:all:orca-main',
      'archived:orca',
    ]);
    final expanded = collapseArchivedSidebarRows(rows, const <String>{
      workbenchArchivedInitiallyCollapsedMarker,
      'archived:alera',
    });
    expect(_rowKeys(expanded), <String>[
      'project:alera',
      'workspace:all:alera-main',
      'inactive:alera',
      'archived:alera',
      'workspace:all:old-side',
      'workspace:all:pinned-old',
      'project:orca',
      'workspace:all:orca-main',
      'archived:orca',
    ]);
  });

  test('collapseArchivedSidebarRows hides only the collapsed scope', () {
    final rows = buildSidebarRows(_state());

    final collapsed = collapseArchivedSidebarRows(rows, <String>{
      'archived:alera',
    });

    expect(_rowKeys(collapsed), <String>[
      'project:alera',
      'workspace:all:alera-main',
      'inactive:alera',
      'workspace:all:feature',
      'archived:alera',
      'project:orca',
      'workspace:all:orca-main',
      'archived:orca',
      'workspace:all:stale',
    ]);

    // Collapsing the global key (section/none grouping idiom) hides its rows.
    final flatRows = buildSidebarRows(
      _state(
        prefs: WorkbenchViewPrefs.defaults.copyWith(
          groupBy: WorkbenchGroupBy.none,
        ),
      ),
    );
    final collapsedFlat = collapseArchivedSidebarRows(flatRows, <String>{
      'archived:global',
    });
    expect(collapsedFlat.whereType<WorkbenchWorkspaceRow>(), hasLength(3));
    expect(
      collapsedFlat.whereType<WorkbenchWorkspaceRow>().every(
        (row) => !row.workspace.isArchived,
      ),
      isTrue,
    );

    // An empty collapse set returns the rows untouched.
    expect(
      identical(collapseArchivedSidebarRows(rows, const <String>{}), rows),
      isTrue,
    );
  });

  test('a terminal or the open workspace stays in the expanded list', () {
    final featureTab = WorkspaceTabRecord(
      id: 'tab-feature',
      workspaceId: 'feature',
      title: 'feature',
      createdAt: _now,
      updatedAt: _now,
    );
    final editorOnly = WorkspaceTabRecord(
      id: 'tab-editor',
      workspaceId: 'notes',
      title: 'readme',
      kind: WorkspaceTabKind.editor,
      createdAt: _now,
      updatedAt: _now,
    );
    final seeded = _state();
    final state = seeded.copyWith(
      activeWorkspaceId: 'orca-main',
      workspacesByProject: <String, List<Workspace>>{
        ...seeded.workspacesByProject,
        'alera': <Workspace>[
          ...seeded.workspacesByProject['alera']!,
          _workspace('notes', 'alera'),
        ],
      },
      tabsByWorkspace: <String, List<WorkspaceTabRecord>>{
        'feature': <WorkspaceTabRecord>[featureTab],
        'notes': <WorkspaceTabRecord>[editorOnly],
      },
    );

    final rows = buildSidebarRows(state);
    expect(_rowKeys(rows), <String>[
      'project:alera',
      'workspace:all:alera-main',
      'workspace:all:feature',
      'inactive:alera',
      'workspace:all:notes',
      'archived:alera',
      'workspace:all:old-side',
      'workspace:all:pinned-old',
      'project:orca',
      'workspace:all:orca-main',
      'archived:orca',
      'workspace:all:stale',
    ]);
    final inactive = rows.whereType<WorkbenchInactiveHeaderRow>().single;
    expect(inactive.key, 'inactive:alera');
    expect(inactive.workspaceCount, 1);
    expect(inactive.indent, 1);
    expect(
      rows
          .whereType<WorkbenchWorkspaceRow>()
          .where((row) => row.workspace.id == 'notes')
          .single
          .indent,
      2,
    );

    final collapsed = collapseArchivedSidebarRows(rows, const <String>{
      workbenchArchivedInitiallyCollapsedMarker,
    });
    expect(
      collapsed.whereType<WorkbenchWorkspaceRow>().map(
        (row) => row.workspace.id,
      ),
      <String>['alera-main', 'feature', 'orca-main'],
    );
    final searching = collapseArchivedSidebarRows(
      rows,
      archivedSidebarCollapseKeysForQuery(const <String>{
        workbenchArchivedInitiallyCollapsedMarker,
      }, 'notes'),
    );
    expect(
      searching.whereType<WorkbenchWorkspaceRow>().map(
        (row) => row.workspace.id,
      ),
      contains('notes'),
    );
  });

  test('an idle main checkout is never folded away', () {
    for (final grouping in WorkbenchGroupBy.values) {
      final rows = buildSidebarRows(
        _state(prefs: WorkbenchViewPrefs.defaults.copyWith(groupBy: grouping)),
      );
      final shown = collapseArchivedSidebarRows(rows, const <String>{
        workbenchArchivedInitiallyCollapsedMarker,
      }).whereType<WorkbenchWorkspaceRow>().map((row) => row.workspace.id);
      expect(
        shown,
        unorderedEquals(<String>['alera-main', 'orca-main']),
        reason: grouping.name,
      );
    }
  });

  test('an active child keeps its parent in the expanded list', () {
    final parent = _workspace('parent', 'alera');
    final child = Workspace(
      id: 'child',
      projectId: 'alera',
      name: 'child',
      path: '/repo/alera/child',
      createdAt: _now,
      updatedAt: _now,
      kind: .linked,
      status: .active,
      parentWorkspaceId: parent.id,
    );
    final idle = _workspace('idle', 'alera');
    final state = _state().copyWith(
      workspacesByProject: <String, List<Workspace>>{
        'alera': <Workspace>[parent, child, idle],
      },
      tabsByWorkspace: <String, List<WorkspaceTabRecord>>{
        child.id: <WorkspaceTabRecord>[
          WorkspaceTabRecord(
            id: 'tab-child',
            workspaceId: child.id,
            title: 'child',
            createdAt: _now,
            updatedAt: _now,
          ),
        ],
      },
    );

    expect(
      buildSidebarRows(state)
          .whereType<WorkbenchWorkspaceRow>()
          .map((row) => row.workspace.id),
      <String>['parent', 'child', 'idle'],
    );
    expect(
      buildSidebarRows(state)
          .whereType<WorkbenchInactiveHeaderRow>()
          .single
          .key,
      'inactive:alera',
    );
  });
}
