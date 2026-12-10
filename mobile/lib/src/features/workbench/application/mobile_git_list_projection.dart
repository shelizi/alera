import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_change_selection.dart';
import 'package:flutter/foundation.dart';

enum MobileGitBranchFilter { all, available, merged }

/// Screen-local presentation memoization. Never caches freshness, connection
/// identity, action eligibility from the Host, or a mutation receipt.
class MobileGitBranchProjectionCache {
  MobileLocalBranchCatalog? _catalog;
  List<String>? _favorites;
  Set<String> _pinned = const {};
  MobileLocalBranch? _current;
  _BranchRows? _local;
  _BranchRows? _remote;

  MobileGitBranchProjection project({
    required MobileLocalBranchCatalog? catalog,
    required MobileProjectBranchFavorites? favorites,
    required bool remote,
    required MobileGitBranchFilter filter,
    required String query,
    required bool favoritesOnly,
  }) {
    final names = favorites?.branches;
    if (!identical(catalog, _catalog) || !listEquals(names, _favorites)) {
      _catalog = catalog;
      // Copy even test/fake clients' mutable favorite lists.
      _favorites = names == null ? null : List.unmodifiable(names);
      _pinned = Set.unmodifiable(names ?? const <String>[]);
      _current = catalog?.find(catalog.branch);
      _local = null;
      _remote = null;
    }
    final rows = remote
        ? (_remote ??= _BranchRows(catalog?.remoteItems ?? const [], _pinned))
        : (_local ??= _BranchRows(catalog?.items ?? const [], _pinned));
    return rows.project(
      query: query.trim().toLowerCase(),
      filter: remote ? MobileGitBranchFilter.all : filter,
      favoritesOnly: favoritesOnly && favorites != null,
      current: _current,
      pinned: _pinned,
    );
  }
}

class MobileGitBranchProjection {
  const MobileGitBranchProjection._(
    this.visible,
    this.allCount,
    this.pinned,
    this.current,
  );
  final List<MobileLocalBranch> visible;
  final int allCount;
  final Set<String> pinned;
  final MobileLocalBranch? current;
}

class _BranchRows {
  _BranchRows(List<MobileLocalBranch> rows, Set<String> pinned)
    : _sorted = _sort(rows, pinned);

  final List<({MobileLocalBranch row, String name})> _sorted;
  (String, MobileGitBranchFilter, bool)? _lastKey;
  MobileGitBranchProjection? _last;

  static List<({MobileLocalBranch row, String name})> _sort(
    List<MobileLocalBranch> rows,
    Set<String> pinned,
  ) {
    final sorted = [...rows]
      ..sort((a, b) {
        final order =
            (pinned.contains(b.name) ? 1 : 0) -
            (pinned.contains(a.name) ? 1 : 0);
        return order == 0 ? a.name.compareTo(b.name) : order;
      });
    return [for (final row in sorted) (row: row, name: row.name.toLowerCase())];
  }

  MobileGitBranchProjection project({
    required String query,
    required MobileGitBranchFilter filter,
    required bool favoritesOnly,
    required MobileLocalBranch? current,
    required Set<String> pinned,
  }) {
    final key = (query, filter, favoritesOnly);
    if (_lastKey == key && _last != null) return _last!;
    final visible = List<MobileLocalBranch>.unmodifiable([
      for (final item in _sorted)
        if ((item.name.contains(query) || item.row.oid.contains(query)) &&
            (!favoritesOnly || pinned.contains(item.row.name)) &&
            (switch (filter) {
              MobileGitBranchFilter.all => true,
              MobileGitBranchFilter.available => !item.row.protected,
              MobileGitBranchFilter.merged =>
                item.row.merged && !item.row.protected,
            }))
          item.row,
    ]);
    _lastKey = key;
    return _last = MobileGitBranchProjection._(
      visible,
      _sorted.length,
      pinned,
      current,
    );
  }
}

/// A single status generation, with one cached selection query per area.
/// Group indices are relative to the first group header; callers add their
/// current header count so busy/permission UI can change independently.
class MobileGitStatusProjectionCache {
  MobileWorkspaceGitStatus? _status;
  MobileGitStatusProjection? _projection;

  MobileGitStatusProjection project(MobileWorkspaceGitStatus status) {
    if (identical(_status, status) && _projection != null) {
      return _projection!;
    }
    _status = status;
    return _projection = MobileGitStatusProjection._(status.items);
  }
}

typedef MobileGitStatusGroup = ({
  String title,
  List<MobileWorkspaceGitStatusEntry> items,
  List<MobileWorkspaceGitStatusEntry> batch,
  bool stage,
});

class MobileGitStatusSelectionProjection {
  const MobileGitStatusSelectionProjection._(this.visible, this.eligible);
  final List<MobileWorkspaceGitStatusEntry> visible;
  final List<MobileWorkspaceGitStatusEntry> eligible;
}

class MobileGitStatusProjection {
  MobileGitStatusProjection._(List<MobileWorkspaceGitStatusEntry> rows) {
    final staged = <MobileWorkspaceGitStatusEntry>[];
    final unstaged = <MobileWorkspaceGitStatusEntry>[];
    final batchStage = <MobileWorkspaceGitStatusEntry>[];
    final batchUnstage = <MobileWorkspaceGitStatusEntry>[];
    for (final item in rows) {
      if (item.staged) {
        staged.add(item);
        if (isSelectableGitChange(item, false)) batchUnstage.add(item);
      }
      if (item.unstaged || !item.staged) {
        unstaged.add(item);
        if (isSelectableGitChange(item, true)) batchStage.add(item);
      }
    }
    _staged = _StatusRows(staged, batchUnstage, false);
    _unstaged = _StatusRows(unstaged, batchStage, true);
    groups = List.unmodifiable([
      if (staged.isNotEmpty)
        (
          title: 'Staged Changes',
          items: _staged.items,
          batch: _staged.batch,
          stage: false,
        ),
      if (unstaged.isNotEmpty)
        (
          title: 'Changes',
          items: _unstaged.items,
          batch: _unstaged.batch,
          stage: true,
        ),
    ]);
    final indices = <Key, int>{};
    var offset = 0;
    for (final group in groups) {
      offset++;
      for (final item in group.items) {
        indices[ValueKey((
              group.stage ? 'changes' : 'staged',
              item.relativePath,
            ))] =
            offset++;
      }
    }
    rowCount = offset;
    _indices = Map.unmodifiable(indices);
  }

  late final _StatusRows _staged;
  late final _StatusRows _unstaged;
  late final List<MobileGitStatusGroup> groups;
  late final Map<Key, int> _indices;
  late final int rowCount;

  int? indexOf(Key key) => _indices[key];

  MobileGitStatusSelectionProjection selection(bool stage, String query) =>
      (stage ? _unstaged : _staged).selection(query.trim().toLowerCase());
}

class _StatusRows {
  _StatusRows(
    List<MobileWorkspaceGitStatusEntry> rows,
    List<MobileWorkspaceGitStatusEntry> batch,
    this.stage,
  ) : items = List.unmodifiable(rows),
      batch = List.unmodifiable(batch),
      _paths = List.unmodifiable(
        rows.map((row) => row.relativePath.toLowerCase()),
      );

  final List<MobileWorkspaceGitStatusEntry> items;
  final List<MobileWorkspaceGitStatusEntry> batch;
  final List<String> _paths;
  final bool stage;
  String? _query;
  MobileGitStatusSelectionProjection? _selection;

  MobileGitStatusSelectionProjection selection(String query) {
    if (_query == query && _selection != null) return _selection!;
    _query = query;
    if (query.isEmpty) {
      return _selection = MobileGitStatusSelectionProjection._(items, batch);
    }
    final visible = <MobileWorkspaceGitStatusEntry>[];
    final eligible = <MobileWorkspaceGitStatusEntry>[];
    for (var i = 0; i < items.length; i++) {
      if (!_paths[i].contains(query)) continue;
      final row = items[i];
      visible.add(row);
      if (isSelectableGitChange(row, stage)) eligible.add(row);
    }
    return _selection = MobileGitStatusSelectionProjection._(
      List.unmodifiable(visible),
      List.unmodifiable(eligible),
    );
  }
}
