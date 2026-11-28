import 'package:directory_tree/directory_tree.dart';
import 'package:flutter/material.dart';
import 'package:flutter_directory_tree/src/controller/directory_tree_controller.dart';
import 'package:flutter_directory_tree/src/controller/selection_controller.dart';
import 'package:flutter_directory_tree/src/theme/directory_tree_theme.dart';
import 'package:flutter_directory_tree/src/widgets/directory_tree_view.dart';
import 'package:flutter_test/flutter_test.dart';

import '../helpers/test_tree.dart';

List<String> _visibleIds(DirectoryTreeController controller) =>
    controller.visibleNodes.map((n) => n.id).toList(growable: false);

void main() {
  test('incremental retention preserves membership and notification parity',
      () {
    final base = buildTestTreeData();
    final controllers = [
      for (final incremental in [false, true])
        DirectoryTreeController(
          data: base,
          selection: SelectionController(mode: SelectionMode.multi),
          lazyLookupIndexes: true,
          trackExpansionChanges: true,
          incrementalStateRetention: incremental,
        ),
    ];
    addTearDown(() {
      for (final c in controllers) {
        c.dispose();
        c.selection.dispose();
      }
    });
    void parity() {
      final a = controllers.first;
      final b = controllers.last;
      expect(b.expansions.expandedIds, a.expansions.expandedIds);
      expect(
          b.selection.selectedIds.toList(), a.selection.selectedIds.toList());
      expect(_visibleIds(b), _visibleIds(a));
    }

    for (final c in controllers) {
      c.expand('docs');
      c.expand('pictures');
      c.selection.addAll(['draft', 'pictures', 'readme', 'vacation']);
      c.rebuild(base);
    }
    parity();
    final nodes = Map<String, TreeNode>.of(base.nodes)
      ..remove('pictures')
      ..remove('vacation');
    nodes['home'] = nodes['home']!.copyWith(childIds: ['docs', 'readme']);
    final next = TreeData(
      nodes: nodes,
      rootId: base.rootId,
      visibleRootId: base.visibleRootId,
    );
    for (final c in controllers) {
      var notifications = 0;
      void listener() => notifications++;
      c.addListener(listener);
      c.rebuild(next, changedNodeIds: {'home', 'pictures', 'vacation'});
      c.removeListener(listener);
      expect(notifications, 1);
      expect(c.selection.selectedIds.toList(), ['draft', 'readme']);
      expect(c.expansions.expandedIds, isNot(contains('pictures')));
    }
    parity();
    for (final c in controllers) {
      c.expansions.setExpanded('outside-graph', true);
      c.selection.addAll(['outside-graph', 'notes']);
      c.rebuild(next, changedNodeIds: {});
      expect(c.expansions.expandedIds, isNot(contains('outside-graph')));
      expect(c.selection.selectedIds, isNot(contains('outside-graph')));
    }
    parity();
    for (final c in controllers) {
      // Journal overflow cannot be treated as a complete sparse delta.
      c.expansions.performBatch(() {
        for (var i = 0; i < 520; i++) {
          c.expansions.setExpanded('unknown-$i', true);
        }
      });
      c.rebuild(next, changedNodeIds: {});
      expect(c.expansions.expandedIds, everyElement(isIn(nodes.keys)));
      c.rebuild(base, tryPreserveState: false, reseedFromCore: true);
      expect(c.selection.selectedIds, isEmpty);
      expect(c.expansions.isExpanded(base.visibleRootId), isTrue);
    }
    parity();
    for (final c in controllers) {
      c.expand('pictures');
      c.selectOnly('vacation');
      // Unknown full replacement must not reuse the previous baseline.
      c.rebuild(next);
    }
    parity();
    expect(controllers.last.selection.selectedIds, isEmpty);
  });

  test('incremental retention respects mutations inside deferred batches', () {
    final base = buildTestTreeData();
    final selection = SelectionController(mode: SelectionMode.multi);
    final controller = DirectoryTreeController(
      data: base,
      selection: selection,
      lazyLookupIndexes: true,
      trackExpansionChanges: true,
      incrementalStateRetention: true,
    );
    addTearDown(controller.dispose);
    addTearDown(selection.dispose);
    controller.rebuild(base);
    selection.performBatch(() {
      selection.addAll(['missing', 'notes']);
      controller.rebuild(base, changedNodeIds: {});
      expect(selection.selectedIds, {'notes'});
      selection.addAll(['missing-again', 'draft']);
    });
    controller.rebuild(base, changedNodeIds: {});
    expect(selection.selectedIds, {'notes', 'draft'});
    controller.expansions.performBatch(() {
      controller.expansions.setExpanded('missing', true);
      controller.rebuild(base, changedNodeIds: {});
      expect(controller.expansions.isExpanded('missing'), isFalse);
      controller.expansions.setExpanded('missing-again', true);
    });
    controller.rebuild(base, changedNodeIds: {});
    expect(controller.expansions.isExpanded('missing-again'), isFalse);
  });

  test('external selection state retains the full validation path', () {
    final base = buildTestTreeData();
    final state = SelectionSet(mode: SelectionMode.multi);
    final selection =
        SelectionController(mode: SelectionMode.multi, state: state);
    final controller = DirectoryTreeController(
      data: base,
      selection: selection,
      lazyLookupIndexes: true,
      trackExpansionChanges: true,
      incrementalStateRetention: true,
    );
    addTearDown(controller.dispose);
    addTearDown(selection.dispose);
    controller.rebuild(base);
    expect(selection.membershipRevision, isNull);
    state.addAll(['missing', 'notes']);
    controller.rebuild(base, changedNodeIds: {});
    expect(selection.selectedIds, {'notes'});
  });

  test('owned selection revision cannot be bypassed through selectedIds', () {
    final selection = SelectionController(mode: SelectionMode.multi);
    addTearDown(selection.dispose);
    selection.addAll(['notes', 'draft']);
    final revision = selection.membershipRevision;
    final view = selection.selectedIds;
    // A mutable copy is fine; mutation of the actual owned set is not.
    try {
      view.add('missing');
    } on UnsupportedError {
      // The upstream set exposes a read-only view.
    }
    expect(selection.isSelected('missing'), isFalse);
    expect(selection.membershipRevision, revision);
    selection.performBatch(() {
      selection.removeAll(['draft']);
      expect(selection.membershipRevision, isNot(revision));
    });
  });

  test('constructor seeds expansion hints from tree data', () {
    final tree = buildTestTreeData();
    final controller = DirectoryTreeController(data: tree);

    expect(controller.expansions.isExpanded(tree.visibleRootId), isTrue);
    expect(controller.expansions.isExpanded('root'), isTrue);
    expect(controller.expansions.isExpanded('docs'), isFalse);
  });

  test('constructor seeds selection hints from tree data when enabled', () {
    final base = buildTestTreeData();
    final nodes = Map<String, TreeNode>.from(base.nodes)
      ..['draft'] = base.nodes['draft']!.copyWith(isSelected: true);
    final tree = TreeData(
      nodes: nodes,
      rootId: base.rootId,
      visibleRootId: base.visibleRootId,
    );

    final seeded = DirectoryTreeController(data: tree);
    expect(seeded.selection.selectedIds, equals({'draft'}));

    final skipped = DirectoryTreeController(
      data: tree,
      seedSelectionFromCore: false,
    );
    expect(skipped.selection.selectedIds, isEmpty);
  });

  test('visibleNodes reflect flatten results and respond to filter', () {
    final controller = DirectoryTreeController(data: buildTestTreeData());

    expect(
      _visibleIds(controller),
      equals(['home', 'docs', 'pictures', 'readme']),
    );

    controller.filterQuery = '  vaca ';

    expect(controller.filterQuery, 'vaca');
    expect(
      _visibleIds(controller),
      equals(['home', 'pictures', 'vacation']),
    );
  });

  test('expand, collapse, and toggle update expansion state', () {
    final controller = DirectoryTreeController(data: buildTestTreeData())
      ..expand('docs');
    expect(controller.expansions.isExpanded('docs'), isTrue);
    expect(_visibleIds(controller), containsAll(['notes', 'draft']));

    controller.collapse('docs');
    expect(controller.expansions.isExpanded('docs'), isFalse);
    expect(_visibleIds(controller), isNot(contains('notes')));

    controller.toggle('pictures');
    expect(controller.expansions.isExpanded('pictures'), isTrue);
  });

  test(
      'recursive expand and collapse affect descendants while keeping root open',
      () {
    final controller = DirectoryTreeController(data: buildTestTreeData())
      ..expand('home', recursive: true);
    expect(controller.expansions.expandedIds,
        containsAll({'home', 'docs', 'pictures'}));

    controller.collapse('home', recursive: true);
    expect(controller.expansions.expandedIds, equals({'root'}));
  });

  test('selectRange and clearSelection manipulate selection controller', () {
    final selection = SelectionController(mode: SelectionMode.multi);
    final controller = DirectoryTreeController(
      data: buildTestTreeData(),
      selection: selection,
    )
      ..expand('docs')
      ..selectRange(anchorId: 'docs', toId: 'notes');
    expect(controller.selection.selectedIds, equals({'docs', 'notes'}));

    controller.clearSelection();
    expect(controller.selection.selectedIds, isEmpty);
  });

  test('rebuild preserves or resets state based on flag', () {
    final tree = buildTestTreeData();
    final controller = DirectoryTreeController(data: tree)
      ..expand('docs')
      ..selectOnly('notes');

    final updatedNodes = Map<String, TreeNode>.from(tree.nodes)
      ..remove('pictures');
    updatedNodes['home'] = updatedNodes['home']!.copyWith(
      childIds: const ['docs', 'readme'],
    );
    final next = TreeData(
      nodes: updatedNodes,
      rootId: tree.rootId,
      visibleRootId: tree.visibleRootId,
    );

    controller.rebuild(next);

    expect(controller.expansions.isExpanded('docs'), isTrue);
    expect(controller.selection.isSelected('notes'), isTrue);
    expect(controller.expansions.isExpanded('pictures'), isFalse);

    controller.rebuild(tree, tryPreserveState: false);
    expect(controller.expansions.expandedIds, equals({tree.visibleRootId}));
    expect(controller.selection.selectedIds, isEmpty);
  });

  test('rebuild with reseedFromCore honors new expansion hints', () {
    final tree = buildTestTreeData();
    final controller = DirectoryTreeController(data: tree)..expand('docs');

    final updatedNodes = Map<String, TreeNode>.from(tree.nodes);
    updatedNodes['docs'] = updatedNodes['docs']!.copyWith(isExpanded: true);
    updatedNodes['pictures'] = updatedNodes['pictures']!.copyWith(
      isExpanded: false,
    );
    updatedNodes['draft'] = updatedNodes['draft']!.copyWith(isSelected: true);
    final next = TreeData(
      nodes: updatedNodes,
      rootId: tree.rootId,
      visibleRootId: tree.visibleRootId,
    );

    controller.rebuild(next, tryPreserveState: false, reseedFromCore: true);

    expect(controller.expansions.expandedIds,
        equals({tree.visibleRootId, 'root', 'docs'}));
    expect(controller.expansions.isExpanded('pictures'), isFalse);
    expect(controller.selection.selectedIds, equals({'draft'}));
  });

  test('reveal expands ancestors and optional selection', () async {
    final controller = DirectoryTreeController(data: buildTestTreeData());

    await controller.reveal(nodeId: 'draft', select: true);

    expect(controller.selection.selectedIds, contains('draft'));
    expect(controller.expansions.isExpanded('docs'), isTrue);
  });

  test('indexOfNode returns visible index', () {
    final controller = DirectoryTreeController(data: buildTestTreeData());
    expect(controller.indexOfNode('home'), 0);
    expect(controller.indexOfNode('docs'), 1);
    expect(controller.indexOfNode('notes'), -1);

    controller.expand('docs');
    expect(controller.indexOfNode('notes'),
        controller.visibleNodes.indexWhere((n) => n.id == 'notes'));

    controller.filterQuery = 'vac';
    expect(controller.indexOfNode('notes'), -1);
  });

  test('reveal accepts virtualPath lookups', () async {
    final controller = DirectoryTreeController(data: buildTestTreeData());

    await controller.reveal(
      virtualPath: '/home/docs/draft.md',
      select: true,
    );

    expect(controller.selection.selectedIds, contains('draft'));
    expect(controller.expansions.isExpanded('docs'), isTrue);
  });

  testWidgets('revealAndScroll scrolls target into view', (tester) async {
    final view = tester.view;
    view.physicalSize = const Size(240, 120);
    view.devicePixelRatio = 1.0;
    addTearDown(() {
      view.resetPhysicalSize();
      view.resetDevicePixelRatio();
    });

    final controller = DirectoryTreeController(data: buildTestTreeData());
    final scrollController = ScrollController();
    const rowHeight = 24.0;

    await tester.pumpWidget(
      MaterialApp(
        home: Directionality(
          textDirection: TextDirection.ltr,
          child: DirectoryTreeTheme(
            data: const DirectoryTreeThemeData(rowHeight: rowHeight),
            child: SizedBox(
              height: rowHeight * 3,
              child: DirectoryTreeView(
                controller: controller,
                scrollController: scrollController,
                showScrollbar: false,
                preserveScrollOnChanges: false,
                nodeBuilder: (context, node, state) => Text(node.name),
              ),
            ),
          ),
        ),
      ),
    );

    await tester.pump();

    expect(scrollController.hasClients, isTrue);
    expect(scrollController.offset, closeTo(0, 0.001));

    await controller.revealAndScroll(
      nodeId: 'draft',
      select: true,
      scrollController: scrollController,
      rowExtent: rowHeight,
      animate: false,
    );

    await tester.pump();

    final expectedIndex = controller.indexOfNode('draft');
    expect(expectedIndex, greaterThanOrEqualTo(0));
    final maxExtent = scrollController.position.maxScrollExtent;
    final targetOffset = expectedIndex * rowHeight;
    expect(
      scrollController.offset,
      closeTo(targetOffset.clamp(0.0, maxExtent), 0.001),
    );
    expect(controller.selection.selectedIds, contains('draft'));

    await tester.pumpWidget(const SizedBox.shrink());
    controller.dispose();
    scrollController.dispose();
  });
}
