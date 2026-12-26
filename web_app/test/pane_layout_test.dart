import 'package:alera_web/src/features/workbench/domain/pane_layout.dart';
import 'package:flutter_test/flutter_test.dart';

const _a = WorkbenchItem.terminal('a');
const _b = WorkbenchItem.terminal('b');
const _c = WorkbenchItem.terminal('c');

Map<int, WorkbenchItem?> _items(PaneLayout layout) => {
  for (final leaf in layout.leaves) leaf.id: leaf.item,
};

/// Terminal b at the right of terminal a.
PaneLayout _split() => const PaneLayout().put(_b, 0, side: .right, current: _a);

void main() {
  test('splitting keeps the shown item and focuses the new pane', () {
    final layout = _split();
    expect(_items(layout), {0: _a, 1: _b});
    expect(layout.focused, 1);
    expect(layout.showing(_a)?.id, 0);
    expect(layout.showing(_b), isNull);
    expect((layout.root as PaneSplit).horizontal, isTrue);
  });

  test('a side before the pane puts the new one first', () {
    final layout = const PaneLayout().put(_b, 0, side: .up, current: _a);
    expect([for (final leaf in layout.leaves) leaf.item], [_b, _a]);
    expect((layout.root as PaneSplit).horizontal, isFalse);
  });

  test('dropping on another pane swaps the two', () {
    final layout = _split().put(_a, 1, side: null, current: _b);
    expect(_items(layout), {0: _b, 1: _a});
    expect(layout.focused, 1);
  });

  test('an item split off its own pane leaves the spare one', () {
    final layout = const PaneLayout().put(
      _a,
      0,
      side: .right,
      current: _a,
      spare: _b,
    );
    expect(_items(layout), {0: _b, 1: _a});
    final alone = const PaneLayout().put(_a, 0, side: .right, current: _a);
    expect(alone.isSplit, isFalse);
  });

  test('an item that moves takes its pane with it', () {
    final three = _split().put(_c, 1, side: .down, current: _b);
    expect(three.leaves, hasLength(3));
    final moved = three.put(_a, 1, side: .right, current: _c);
    expect(moved.leaves, hasLength(3));
    expect([for (final leaf in moved.leaves) leaf.item], [_b, _a, _c]);
  });

  test('there are never more than four panes', () {
    var layout = const PaneLayout();
    var current = const WorkbenchItem.terminal('0');
    for (var index = 1; index <= 6; index++) {
      final next = WorkbenchItem.terminal('$index');
      layout = layout.put(next, layout.focused, side: .down, current: current);
      current = next;
    }
    expect(layout.leaves, hasLength(PaneLayout.maxPanes));
    expect(layout.canSplit, isFalse);
  });

  test('closing gives the space to the neighbour', () {
    final layout = _split().close(1, current: _b);
    expect(_items(layout), {0: _a});
    expect(layout.focused, 0);
    expect(layout.close(0, current: _a).leaves, hasLength(1));
  });

  test('a pane cannot be dragged away', () {
    final root = _split().resize(2, 0).root as PaneSplit;
    expect(root.fraction, greaterThan(0));
  });

  test('an item chosen for the focused pane leaves the others', () {
    final layout = _split().focus(1, current: _a);
    expect(_items(layout), {0: null, 1: _a});
  });
}
