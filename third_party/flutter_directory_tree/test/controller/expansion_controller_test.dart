import 'package:directory_tree/directory_tree.dart';
import 'package:flutter_directory_tree/src/controller/expansion_controller.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
      'tracked revisions preserve batching, no-ops, and independent membership',
      () {
    final initial = {'a', 'b'};
    final controller = ExpansionController(
      initiallyExpanded: initial,
      trackChanges: true,
    );
    addTearDown(controller.dispose);
    ExpansionChangeView view() => controller.expandedIds as ExpansionChangeView;
    final before = view();
    initial.add('external');
    expect(controller.isExpanded('external'), isFalse);
    var notifications = 0;
    final observed = <Set<String>?>[];
    controller.addListener(() {
      notifications++;
      observed.add(view().changesSince(before));
    });
    controller.setExpanded('a', true);
    controller.setExpanded('missing', false);
    expect(view().changesSince(before), isEmpty);
    expect(notifications, 0);
    controller.performBatch(() {
      controller.toggle('a');
      controller.performBatch(() {
        controller.expandAll(['c', 'd', 'c']);
        controller.toggle('a');
      });
      controller.retainWhere((id) => id != 'b');
    });
    expect(notifications, 1);
    expect(observed.single, {'a', 'b', 'c', 'd'});
    expect(view(), {'a', 'c', 'd'});
    expect(() => view().add('outside'), throwsUnsupportedError);
    expect(() => view().remove('a'), throwsUnsupportedError);
    final after = view();
    controller.collapseAll();
    expect(view().changesSince(after), {'a', 'c', 'd'});
    expect(view(), isEmpty);
    expect(after.changesSince(before), isNull);
  });

  test('tracked revisions reject expired histories, resets and foreign sources',
      () {
    final controller = ExpansionController(trackChanges: true);
    final foreign = ExpansionController(trackChanges: true);
    addTearDown(controller.dispose);
    addTearDown(foreign.dispose);
    ExpansionChangeView view() => controller.expandedIds as ExpansionChangeView;
    final initial = view();
    controller.expandAll(List.generate(512, (i) => 'id-$i'));
    final limit = view();
    expect(limit.changesSince(initial)?.length, 512);
    controller.setExpanded('extra', true);
    final overflow = view();
    expect(overflow.changesSince(initial), isNull);
    expect(overflow.changesSince(limit), {'extra'});
    expect(overflow.changesSince(foreign.expandedIds as ExpansionChangeView),
        isNull);
    controller.collapseAll();
    final cleared = view();
    expect(cleared.changesSince(overflow), isNull);
    expect(cleared, isEmpty);
    controller.toggle('fresh');
    expect(view().changesSince(cleared), {'fresh'});
    expect(view().changesSince(view()), isEmpty);
  });

  test('tracking stays disabled for externally mutable ExpansionSet', () {
    final state = ExpansionSet(initiallyExpanded: {'first'});
    final controller = ExpansionController(state: state, trackChanges: true);
    addTearDown(controller.dispose);
    expect(controller.expandedIds, isNot(isA<ExpansionChangeView>()));
    state.setExpanded('external', true);
    expect(controller.isExpanded('external'), isTrue);
    expect(controller.expandedIds, contains('external'));
  });

  test('setExpanded adds and removes ids', () {
    final controller = ExpansionController()..setExpanded('a', true);
    expect(controller.isExpanded('a'), isTrue);

    controller.setExpanded('a', false);
    expect(controller.isExpanded('a'), isFalse);
  });

  test('toggle flips expansion state', () {
    final controller = ExpansionController()..toggle('b');
    expect(controller.isExpanded('b'), isTrue);

    controller.toggle('b');
    expect(controller.isExpanded('b'), isFalse);
  });

  test('expandAll, collapseAll, retainWhere manage bulk state', () {
    final controller = ExpansionController(initiallyExpanded: {'a'})
      ..expandAll(['b', 'c']);
    expect(controller.expandedIds, containsAll({'a', 'b', 'c'}));

    controller.retainWhere((id) => id != 'b');
    expect(controller.expandedIds, isNot(contains('b')));

    controller.collapseAll();
    expect(controller.expandedIds, isEmpty);
  });

  test('performBatch coalesces notifications and supports nesting', () {
    final controller = ExpansionController();
    var notifications = 0;
    controller
      ..addListener(() => notifications++)
      ..performBatch(() {
        controller
          ..setExpanded('a', true)
          ..setExpanded('b', true);
      });

    expect(controller.expandedIds, containsAll({'a', 'b'}));
    expect(notifications, 1);

    notifications = 0;
    controller.performBatch(() {
      controller
        ..performBatch(() {
          controller.setExpanded('c', true);
        })
        ..setExpanded('a', false);
    });

    expect(controller.expandedIds, containsAll({'b', 'c'}));
    expect(controller.expandedIds, isNot(contains('a')));
    expect(notifications, 1);
  });
}
