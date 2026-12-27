import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';

/// Something a tab stands for: a terminal by its tab id, or an opened file.
class const WorkbenchItem._({
  final String? tabId,
  final WorkbenchDocument? document,
}) {
  const new terminal(String tabId) : this._(tabId: tabId);
  const new document(WorkbenchDocument document) : this._(document: document);

  /// What [place] shows, or null when it leaves that open.
  static WorkbenchItem? of(WorkbenchPlace? place) => switch (place) {
    WorkbenchPlace(showDocument: true, :final document?) => .document(document),
    WorkbenchPlace(:final tabId?) => .terminal(tabId),
    _ => null,
  };

  factory fromJson(Object? json) => switch (json) {
    final String tabId => .terminal(tabId),
    _ => .document(.fromJson(json! as Map<String, Object?>)),
  };

  Object toJson() => tabId ?? document!.toJson();

  @override
  bool operator ==(Object other) =>
      other is WorkbenchItem &&
      other.tabId == tabId &&
      other.document == document;

  @override
  int get hashCode => Object.hash(tabId, document);
}

enum PaneSide(
  final String label, {
  required final bool horizontal,
  required final bool before,
}) {
  right('Split Right', horizontal: true, before: false),
  down('Split Down', horizontal: false, before: false),
  left('Split Left', horizontal: true, before: true),
  up('Split Up', horizontal: false, before: true),
}

sealed class const PaneNode() {
  static PaneNode fromJson(Object? json) {
    final node = json! as Map<String, Object?>;
    final id = node['id']! as int;
    if (!node.containsKey('first')) {
      final item = node['item'];
      return PaneLeaf(id, item == null ? null : .fromJson(item));
    }
    return PaneSplit(
      id: id,
      horizontal: node['horizontal'] == true,
      fraction: (node['fraction']! as num).toDouble(),
      first: fromJson(node['first']),
      second: fromJson(node['second']),
    );
  }

  Map<String, Object?> toJson() => switch (this) {
    PaneLeaf(:final id, :final item) => {'id': id, 'item': ?item?.toJson()},
    PaneSplit(
      :final id,
      :final horizontal,
      :final fraction,
      :final first,
      :final second,
    ) =>
      {
        'id': id,
        'horizontal': horizontal,
        'fraction': fraction,
        'first': first.toJson(),
        'second': second.toJson(),
      },
  };
}

class const PaneLeaf(final int id, final WorkbenchItem? item) extends PaneNode;

class const PaneSplit({
  required final int id,
  required final bool horizontal,

  /// The share of the first side.
  required final double fraction,
  required final PaneNode first,
  required final PaneNode second,
}) extends PaneNode {
  PaneSplit copyWith({double? fraction, PaneNode? first, PaneNode? second}) =>
      PaneSplit(
        id: id,
        horizontal: horizontal,
        fraction: fraction ?? this.fraction,
        first: first ?? this.first,
        second: second ?? this.second,
      );
}

/// How the middle is divided. Every tab belongs to one pane, and every pane
/// shows one of its tabs.
class const PaneLayout({
  final PaneNode root = const PaneLeaf(0, null),
  final int focused = 0,
  final int nextId = 1,

  /// The pane of each tab that was placed, and the one all others are in.
  final Map<WorkbenchItem, int> homes = const {},
  final int home = 0,
}) {
  factory fromJson(Object json) {
    final layout = json as Map<String, Object?>;
    return PaneLayout(
      root: PaneNode.fromJson(layout['root']),
      focused: layout['focused']! as int,
      nextId: layout['nextId']! as int,
      home: layout['home']! as int,
      homes: {
        for (final home in layout['homes']! as List<Object?>)
          if (home case [final item, final int pane])
            WorkbenchItem.fromJson(item): pane,
      },
    );
  }

  Map<String, Object?> toJson() => {
    'root': root.toJson(),
    'focused': focused,
    'nextId': nextId,
    'home': home,
    'homes': [
      for (final MapEntry(:key, :value) in homes.entries) [key.toJson(), value],
    ],
  };

  static const maxPanes = 4;
  static const _minFraction = 0.15;

  List<PaneLeaf> get leaves => _leaves(root).toList();
  bool get isSplit => root is PaneSplit;
  bool get canSplit => leaves.length < maxPanes;

  int paneOf(WorkbenchItem item) => homes[item] ?? home;

  /// What [pane] was last asked to show. It may have been closed since.
  WorkbenchItem? shownIn(int pane) =>
      leaves.where((leaf) => leaf.id == pane).firstOrNull?.item;

  static Iterable<PaneLeaf> _leaves(PaneNode node) sync* {
    switch (node) {
      case PaneLeaf():
        yield node;
      case PaneSplit(:final first, :final second):
        yield* _leaves(first);
        yield* _leaves(second);
    }
  }

  PaneLayout _with({
    PaneNode? root,
    int? focused,
    int? nextId,
    Map<WorkbenchItem, int>? homes,
    int? home,
  }) => PaneLayout(
    root: root ?? this.root,
    focused: focused ?? this.focused,
    nextId: nextId ?? this.nextId,
    homes: homes ?? this.homes,
    home: home ?? this.home,
  );

  /// Takes [item] to [pane], shows it there and focuses that pane.
  PaneLayout show(WorkbenchItem item, int pane) => _with(
    focused: pane,
    homes: {...homes, item: pane},
    root: _edit(
      root,
      (leaf) => leaf.id == pane
          ? PaneLeaf(pane, item)
          : leaf.item == item
          ? PaneLeaf(leaf.id, null)
          : leaf,
    ),
  );

  /// Moves [item], one of [items], to [pane] or to a new one at a [side] of
  /// it. A pane that loses its last tab goes away.
  PaneLayout put(
    WorkbenchItem item,
    int pane, {
    required PaneSide? side,
    required Iterable<WorkbenchItem> items,
  }) {
    final from = paneOf(item);
    final emptied = !items.any(
      (other) => other != item && paneOf(other) == from,
    );
    if (from == pane && emptied && side != null) return this;
    if (side == null) {
      final moved = show(item, pane);
      return emptied && from != pane ? moved._remove(from, pane) : moved;
    }
    if (!emptied && !canSplit) return this;
    final split = _with(
      nextId: nextId + 2,
      root: _edit(root, (leaf) {
        if (leaf.id != pane) return leaf;
        final added = PaneLeaf(nextId, null);
        return PaneSplit(
          id: nextId + 1,
          horizontal: side.horizontal,
          fraction: 0.5,
          first: side.before ? added : leaf,
          second: side.before ? leaf : added,
        );
      }),
    ).show(item, nextId);
    return emptied ? split._remove(from, pane) : split;
  }

  PaneLayout focus(int pane) => _with(focused: pane);

  /// Joins the tabs of [pane] with those of its neighbour, which then shows
  /// what [pane] showed.
  PaneLayout close(int pane) {
    final neighbour = _neighbour(root, pane);
    if (neighbour == null) return this;
    final shown = shownIn(pane);
    final joined = _remove(pane, neighbour);
    return shown == null
        ? joined.focus(neighbour)
        : joined.show(shown, neighbour);
  }

  /// Takes away the panes that hold none of [items].
  PaneLayout tidy(Iterable<WorkbenchItem> items) {
    final used = {for (final item in items) paneOf(item)};
    var layout = this;
    for (final leaf in leaves) {
      if (used.contains(leaf.id)) continue;
      final neighbour = _neighbour(layout.root, leaf.id);
      if (neighbour != null) layout = layout._remove(leaf.id, neighbour);
    }
    return layout;
  }

  /// [heir] gets the tabs of [pane], and the focus when it was there.
  PaneLayout _remove(int pane, int heir) => _with(
    root: _without(root, pane),
    focused: focused == pane ? heir : focused,
    home: home == pane ? heir : home,
    homes: {
      for (final MapEntry(:key, :value) in homes.entries)
        key: value == pane ? heir : value,
    },
  );

  PaneLayout resize(int split, double fraction) => _with(
    root: _resized(root, split, fraction.clamp(_minFraction, 1 - _minFraction)),
  );

  /// The first pane at the other side of the split [pane] is in.
  static int? _neighbour(PaneNode node, int pane) {
    if (node is! PaneSplit) return null;
    for (final (side, other) in [
      (node.first, node.second),
      (node.second, node.first),
    ]) {
      if (side is PaneLeaf && side.id == pane) return _leaves(other).first.id;
    }
    return _neighbour(node.first, pane) ?? _neighbour(node.second, pane);
  }

  static PaneNode _edit(PaneNode node, PaneNode Function(PaneLeaf leaf) edit) =>
      switch (node) {
        PaneLeaf() => edit(node),
        PaneSplit() => node.copyWith(
          first: _edit(node.first, edit),
          second: _edit(node.second, edit),
        ),
      };

  static PaneNode _resized(PaneNode node, int split, double fraction) =>
      switch (node) {
        PaneSplit() when node.id == split => node.copyWith(fraction: fraction),
        PaneSplit() => node.copyWith(
          first: _resized(node.first, split, fraction),
          second: _resized(node.second, split, fraction),
        ),
        PaneLeaf() => node,
      };

  static PaneNode? _without(PaneNode node, int pane) {
    switch (node) {
      case PaneLeaf():
        return node.id == pane ? null : node;
      case PaneSplit():
        final first = _without(node.first, pane);
        final second = _without(node.second, pane);
        if (first == null) return second;
        if (second == null) return first;
        return node.copyWith(first: first, second: second);
    }
  }
}
