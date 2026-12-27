import 'package:alera_web/src/features/workbench/domain/pane_layout.dart';
import 'package:alera_web/src/features/workbench/presentation/pane_view.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const _a = WorkbenchItem.terminal('a');
const _b = WorkbenchItem.terminal('b');
const _c = WorkbenchItem.terminal('c');
const _all = [_a, _b, _c];

Map<int, WorkbenchItem?> _items(PaneLayout layout) => {
  for (final leaf in layout.leaves) leaf.id: leaf.item,
};

/// Tab b in pane 1, at the right of pane 0 with a and c.
PaneLayout _split() =>
    const PaneLayout().show(_a, 0).put(_b, 0, side: .right, items: _all);

void main() {
  test('splitting takes one tab to the new pane and focuses it', () {
    final layout = _split();
    expect(_items(layout), {0: _a, 1: _b});
    expect(layout.focused, 1);
    expect([for (final item in _all) layout.paneOf(item)], [0, 1, 0]);
    expect((layout.root as PaneSplit).horizontal, isTrue);
  });

  test('a side before the pane puts the new one first', () {
    final layout = const PaneLayout()
        .show(_a, 0)
        .put(_b, 0, side: .up, items: _all);
    expect([for (final leaf in layout.leaves) leaf.item], [_b, _a]);
    expect((layout.root as PaneSplit).horizontal, isFalse);
  });

  test('a moved tab joins the others of that pane', () {
    final layout = _split().put(_a, 1, side: null, items: _all);
    expect(_items(layout), {0: null, 1: _a});
    expect([for (final item in _all) layout.paneOf(item)], [1, 1, 0]);
    expect(layout.focused, 1);
  });

  test('a pane goes away with its last tab', () {
    final moved = _split().put(_b, 0, side: null, items: _all);
    expect(_items(moved), {0: _b});
    expect(moved.focused, 0);

    // It also makes room for the pane it goes to.
    final turned = _split().put(_b, 0, side: .down, items: _all);
    expect([for (final leaf in turned.leaves) leaf.item], [_a, _b]);
    expect((turned.root as PaneSplit).horizontal, isFalse);

    final closed = _split().tidy(const [_a, _c]);
    expect(_items(closed), {0: _a});
    expect(closed.focused, 0);
    expect(closed.tidy(const []).leaves, hasLength(1));
  });

  test('the only tab of a pane cannot be split off it', () {
    final alone = const PaneLayout().show(_a, 0);
    expect(alone.put(_a, 0, side: .right, items: const [_a]), same(alone));
  });

  test('new tabs still have a pane when the first one is gone', () {
    final layout = _split().tidy(const [_b]);
    expect(layout.leaves.single.id, 1);
    expect(layout.paneOf(const .terminal('new')), 1);
  });

  test('there are never more than four panes', () {
    final items = [
      for (var index = 0; index < 9; index++) WorkbenchItem.terminal('$index'),
    ];
    var layout = const PaneLayout();
    for (final item in items.skip(1)) {
      layout = layout.put(item, layout.focused, side: .down, items: items);
    }
    expect(layout.leaves, hasLength(PaneLayout.maxPanes));
    expect(layout.canSplit, isFalse);
  });

  test('closing a split joins its tabs with those beside it', () {
    final layout = _split().close(1);
    expect(_items(layout), {0: _b});
    expect([for (final item in _all) layout.paneOf(item)], [0, 0, 0]);
    expect(layout.focused, 0);
    expect(layout.close(0), same(layout));
  });

  test('a pane cannot be dragged away', () {
    final split = _split();
    final root = split.resize(split.root is PaneSplit ? 2 : 0, 0).root;
    expect((root as PaneSplit).fraction, greaterThan(0));
  });

  test('the middle of a pane is not one of its sides', () {
    const pane = Size(1000, 500);
    expect(paneSideAt(const Offset(500, 250), pane), isNull);
    expect(paneSideAt(const Offset(10, 250), pane), PaneSide.left);
    expect(paneSideAt(const Offset(990, 250), pane), PaneSide.right);
    expect(paneSideAt(const Offset(500, 10), pane), PaneSide.up);
    expect(paneSideAt(const Offset(500, 490), pane), PaneSide.down);
  });
}
