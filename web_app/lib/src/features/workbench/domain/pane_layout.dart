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

sealed class const PaneNode();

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

/// How the middle is divided. The focused pane shows what the workbench place
/// says; the others keep the item they were left with.
class const PaneLayout({
  final PaneNode root = const PaneLeaf(0, null),
  final int focused = 0,
  final int nextId = 1,
}) {
  static const maxPanes = 4;
  static const _minFraction = 0.15;

  List<PaneLeaf> get leaves => _leaves(root).toList();
  bool get isSplit => root is PaneSplit;
  bool get canSplit => leaves.length < maxPanes;

  static Iterable<PaneLeaf> _leaves(PaneNode node) sync* {
    switch (node) {
      case PaneLeaf():
        yield node;
      case PaneSplit(:final first, :final second):
        yield* _leaves(first);
        yield* _leaves(second);
    }
  }

  /// The unfocused pane showing [item].
  PaneLeaf? showing(WorkbenchItem item) => leaves
      .where((leaf) => leaf.id != focused && leaf.item == item)
      .firstOrNull;

  /// Shows [item] in [pane], or in a new one at a [side] of it, and focuses
  /// that. [current] is what the focused pane shows at the moment. Two panes
  /// swap their items. An item that is split off its own pane leaves [spare]
  /// there, and stays where it is when there is none.
  PaneLayout put(
    WorkbenchItem item,
    int pane, {
    required PaneSide? side,
    required WorkbenchItem? current,
    WorkbenchItem? spare,
  }) {
    final before = _remembering(current);
    final from = before.leaves.where((leaf) => leaf.item == item).firstOrNull;
    if (side == null) {
      final displaced = before.leaves
          .firstWhere((leaf) => leaf.id == pane)
          .item;
      return PaneLayout(
        focused: pane,
        nextId: nextId,
        root: _edit(
          before.root,
          (leaf) => leaf.id == pane
              ? PaneLeaf(pane, item)
              : leaf.id == from?.id
              ? PaneLeaf(leaf.id, displaced)
              : leaf,
        ),
      );
    }
    final own = from?.id == pane;
    if (own && spare == null) return this;
    // An item that moves away takes its pane with it.
    if ((own || from == null) && !canSplit) return this;
    final kept = own || from == null
        ? before.root
        : _without(before.root, from.id)!;
    final added = PaneLeaf(nextId, item);
    return PaneLayout(
      focused: nextId,
      nextId: nextId + 2,
      root: _edit(kept, (leaf) {
        if (leaf.id != pane) return leaf;
        final stays = own ? PaneLeaf(pane, spare) : leaf;
        return PaneSplit(
          id: nextId + 1,
          horizontal: side.horizontal,
          fraction: 0.5,
          first: side.before ? added : stays,
          second: side.before ? stays : added,
        );
      }),
    );
  }

  PaneLayout focus(int pane, {required WorkbenchItem? current}) => PaneLayout(
    root: _remembering(current).root,
    focused: pane,
    nextId: nextId,
  );

  /// Gives the space of [pane] to its neighbour.
  PaneLayout close(int pane, {required WorkbenchItem? current}) {
    if (!isSplit) return this;
    final root = _without(_remembering(current).root, pane)!;
    return PaneLayout(
      root: root,
      focused: pane == focused ? _leaves(root).first.id : focused,
      nextId: nextId,
    );
  }

  PaneLayout resize(int split, double fraction) => PaneLayout(
    focused: focused,
    nextId: nextId,
    root: _resized(root, split, fraction.clamp(_minFraction, 1 - _minFraction)),
  );

  PaneLayout _remembering(WorkbenchItem? current) => PaneLayout(
    focused: focused,
    nextId: nextId,
    root: _edit(
      root,
      (leaf) => leaf.id == focused
          ? PaneLeaf(leaf.id, current)
          // An item is only ever in one pane.
          : leaf.item != null && leaf.item == current
          ? PaneLeaf(leaf.id, null)
          : leaf,
    ),
  );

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
