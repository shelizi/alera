import 'dart:collection';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_change_selection.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_list_projection.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

MobileLocalBranch branch(
  String name, {
  bool protected = false,
  bool merged = false,
  bool remote = false,
  String oid = '0123456789abcdef0123456789abcdef01234567',
}) => MobileLocalBranch(
  name: name,
  oid: oid,
  protected: protected,
  merged: merged,
  remote: remote,
);

MobileLocalBranchCatalog catalog(
  List<MobileLocalBranch> local,
  List<MobileLocalBranch> remote, {
  String instance = 'i',
}) => MobileLocalBranchCatalog(
  workspaceId: 'ws',
  projectId: 'p',
  instanceId: instance,
  branch: 'main',
  headOid: '0123456789abcdef0123456789abcdef01234567',
  operationInProgress: false,
  truncated: false,
  items: local,
  remoteItems: remote,
  remoteActions: true,
);

MobileWorkspaceGitStatus status(List<MobileWorkspaceGitStatusEntry> items) =>
    MobileWorkspaceGitStatus(items: List.unmodifiable(items), truncated: false);

MobileWorkspaceGitStatusEntry change(
  String path, {
  bool staged = false,
  bool unstaged = true,
  bool untracked = false,
  String status = 'modified',
}) => MobileWorkspaceGitStatusEntry(
  relativePath: path,
  status: status,
  staged: staged,
  unstaged: unstaged,
  untracked: untracked,
);

void main() {
  test('branch projection preserves exact legacy sorting, search and filter semantics', () {
    final local = [
      branch('main', protected: true, merged: true),
      branch('z/Topic', merged: true),
      branch('A/topic'),
      branch('held', protected: true, merged: true),
      branch('other', oid: 'ffffffffffffffffffffffffffffffffffffffff'),
    ];
    final remote = [
      branch('origin/Z', remote: true, protected: true),
      branch('origin/a', remote: true, protected: true),
    ];
    final model = catalog(local, remote);
    final cache = MobileGitBranchProjectionCache();
    final favorites = MobileProjectBranchFavorites(
      scopeKey: 'p',
      branches: ['z/Topic', 'origin/Z'],
    );
    for (final remoteScope in [false, true]) {
      for (final filter in MobileGitBranchFilter.values) {
        for (final only in [false, true]) {
          for (final saved in [null, favorites]) {
            for (final query in ['', ' TOPIC ', 'origin/', 'FFFF', 'missing']) {
              final pinned = saved?.branches.toSet() ?? <String>{};
              final needle = query.trim().toLowerCase();
              final all = remoteScope ? remote : local;
              final expected =
                  all
                      .where(
                        (item) =>
                            (item.name.toLowerCase().contains(needle) ||
                                item.oid.contains(needle)) &&
                            (!only ||
                                saved == null ||
                                pinned.contains(item.name)) &&
                            (remoteScope ||
                                switch (filter) {
                                  MobileGitBranchFilter.all => true,
                                  MobileGitBranchFilter.available =>
                                    !item.protected,
                                  MobileGitBranchFilter.merged =>
                                    item.merged && !item.protected,
                                }),
                      )
                      .toList()
                    ..sort((a, b) {
                      final order =
                          (pinned.contains(b.name) ? 1 : 0) -
                          (pinned.contains(a.name) ? 1 : 0);
                      return order == 0 ? a.name.compareTo(b.name) : order;
                    });
              final actual = cache.project(
                catalog: model,
                favorites: saved,
                remote: remoteScope,
                filter: filter,
                query: query,
                favoritesOnly: only,
              );
              expect(actual.visible, orderedEquals(expected));
              expect(actual.allCount, all.length);
              expect(actual.current, same(local.first));
              expect(actual.pinned, pinned);
            }
          }
        }
      }
    }
  });

  test('branch projections reuse across rebuilds and perspectives; favorites and generation invalidate', () {
    final local = List.generate(512, (i) => branch('feature/$i'));
    final remote = List.generate(
      512,
      (i) => branch('origin/$i', remote: true, protected: true),
    );
    final model = catalog(local, remote);
    final cache = MobileGitBranchProjectionCache();
    final names = ['feature/100'];
    final favorites = MobileProjectBranchFavorites(
      scopeKey: 'p',
      branches: names,
    );
    MobileGitBranchProjection read({
      bool remote = false,
      String query = '',
      MobileLocalBranchCatalog? source,
      MobileProjectBranchFavorites? saved,
    }) => cache.project(
      catalog: source ?? model,
      favorites: saved ?? favorites,
      remote: remote,
      filter: MobileGitBranchFilter.all,
      query: query,
      favoritesOnly: false,
    );
    final localView = read();
    final remoteView = read(remote: true);
    final localResults = HashSet<MobileGitBranchProjection>.identity();
    final remoteResults = HashSet<MobileGitBranchProjection>.identity();
    for (var i = 0; i < 100; i++) {
      localResults.add(read());
      remoteResults.add(read(remote: true));
    }
    expect(localResults.single, same(localView));
    expect(remoteResults.single, same(remoteView));
    expect(localView.visible.first.name, 'feature/100');
    expect(read(query: ' FEATURE/1 ').visible, isNotEmpty);
    final query = read(query: 'feature/1');
    expect(read(query: ' FEATURE/1 '), same(query));
    names[0] = 'feature/99';
    final changed = read();
    expect(changed, isNot(same(localView)));
    expect(changed.visible.first.name, 'feature/99');
    expect(localView.pinned, {'feature/100'});
    expect(() => changed.visible.clear(), throwsUnsupportedError);
    expect(() => changed.pinned.clear(), throwsUnsupportedError);
    final replaced = catalog([branch('new')], [], instance: 'replacement');
    expect(read(source: replaced).visible.single.name, 'new');
    final hidden = cache.project(
      catalog: null,
      favorites: null,
      remote: false,
      filter: MobileGitBranchFilter.all,
      query: '',
      favoritesOnly: false,
    );
    expect(hidden.visible, isEmpty);
    expect(hidden.current, isNull);
    expect(hidden.pinned, isEmpty);
  });

  test('status projection preserves both areas, selection safety and exact relative row offsets', () {
    final both = change('src/Both.dart', staged: true);
    final staged = change('src/Staged.dart', staged: true, unstaged: false);
    final conflict = change('src/conflict.dart', status: 'conflict');
    final renamed = change('src/renamed.dart', status: 'renamed', staged: true);
    final untracked = change('README', untracked: true);
    final rows = [both, staged, conflict, renamed, untracked];
    final model = status(rows);
    final cache = MobileGitStatusProjectionCache();
    final result = cache.project(model);
    expect(result.groups.map((group) => group.title), [
      'Staged Changes',
      'Changes',
    ]);
    for (final group in result.groups) {
      final expected = rows
          .where(
            group.stage
                ? (item) => item.unstaged || !item.staged
                : (item) => item.staged,
          )
          .toList();
      expect(group.items, orderedEquals(expected));
      expect(
        group.batch,
        orderedEquals(
          expected.where((item) => isSelectableGitChange(item, group.stage)),
        ),
      );
    }
    expect(result.rowCount, 9);
    expect(result.indexOf(const ValueKey(('staged', 'src/Both.dart'))), 1);
    expect(result.indexOf(const ValueKey(('changes', 'src/Both.dart'))), 5);
    expect(result.indexOf(const ValueKey(('changes', 'README'))), 8);
    expect(result.indexOf(const ValueKey(('staged', 'README'))), isNull);
    final selection = result.selection(true, ' SRC/ ');
    expect(selection.visible, orderedEquals([both, conflict, renamed]));
    expect(selection.eligible, [both]);
    expect(result.selection(true, 'src/'), same(selection));
    expect(result.selection(false, '').eligible, [both, staged]);
    expect(result.selection(true, 'SRC/'), same(selection));
    expect(() => selection.visible.clear(), throwsUnsupportedError);
    final changed = cache.project(status([staged]));
    expect(changed, isNot(same(result)));
    expect(changed.rowCount, 2);
    expect(changed.selection(true, '').visible, isEmpty);
    expect(cache.project(status([])).rowCount, 0);
  });

  test('400 logical status rows reuse a single grouping and filter projection across 100 rebuilds', () {
    final model = status(
      List.generate(
        200,
        (i) => change('src/file$i.dart', staged: true, unstaged: true),
      ),
    );
    final cache = MobileGitStatusProjectionCache();
    final groups = HashSet<MobileGitStatusProjection>.identity();
    final selections = HashSet<MobileGitStatusSelectionProjection>.identity();
    for (var i = 0; i < 100; i++) {
      final projection = cache.project(model);
      groups.add(projection);
      selections.add(projection.selection(true, 'src/file'));
      expect(projection.rowCount, 402);
    }
    expect(groups.length, 1);
    expect(selections.length, 1);
    expect(groups.single.groups.expand((group) => group.items).length, 400);
    expect(selections.single.eligible.length, 200);
  });
}
