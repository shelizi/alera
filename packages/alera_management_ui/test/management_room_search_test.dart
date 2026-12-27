import 'package:alera_management/alera_management.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

/// Answers a search from its messages, and keeps pins.
class _Searched extends Rooms {
  _Searched({List<String> features = const ['search', 'pins']}) {
    _features = features;
    _tell();
    host.answers['searchRoomMessages'] = (request) {
      searched.add(request);
      if (refuse) throw StateError('gone');
      final before = request['beforeSequence'] as int?;
      final found = [
        for (final message in messages)
          if ((message['text'] as String).contains(
                request['text'] as String? ?? '',
              ) &&
              (before == null || (message['sequence'] as int) < before))
            message,
      ];
      return {
        'messages': found.length > 2 ? found.sublist(found.length - 2) : found,
        'hasMore': found.length > 2,
      };
    };
    host.answers['pinRoomMessage'] = (request) {
      pinned.add(request);
      if (refuse) throw StateError('gone');
      final id = request['messageId'];
      pins = [
        if (request['pinned'] == true)
          messages.firstWhere((message) => message['id'] == id),
        for (final pin in pins)
          if (pin['id'] != id) pin,
      ];
      _tell();
      changes.add(null);
      return {'saved': true};
    };
    host.answers['roomRelations'] = (request) => {'messages': messages};
  }
  late final List<String> _features;
  final searched = <ManagementJson>[];
  final pinned = <ManagementJson>[];
  List<ManagementJson> pins = [];
  void _tell() =>
      extra = {'features': _features, 'pins': pins, 'showsRelations': true};
}

final _field = find.byKey(const Key('management-room-search'));
final _button = find.byKey(const Key('management-room-panel-search'));
final _pins = find.byKey(const Key('management-room-pins'));
Finder _found(int message) =>
    find.byKey(ValueKey('management-found-message-$message'));

Future<void> _open(
  WidgetTester tester,
  Rooms rooms, {
  double width = 760,
  bool phone = false,
}) async {
  await tester.pumpWidget(rooms.panel(phone: phone));
  await settle(tester);
  await tester.tap(find.byKey(entrance));
  await settle(tester);
  await tester.pumpWidget(rooms.panel(width: width, phone: phone));
  await settle(tester);
}

Future<void> _choose(WidgetTester tester, String filter, String name) async {
  await tester.tap(find.byKey(ValueKey('management-room-search-$filter')));
  await tester.pumpAndSettle();
  // The entry around the words takes the tap.
  await tester.tap(find.text(name).last, warnIfMissed: false);
  await tester.pumpAndSettle();
}

/// The menu of a message.
Future<void> _menu(WidgetTester tester, String text, String item) async {
  final gesture = await tester.startGesture(
    tester.getCenter(find.text(text).last),
    kind: PointerDeviceKind.mouse,
    buttons: kSecondaryButton,
  );
  await gesture.up();
  await tester.pumpAndSettle();
  await tester.tap(find.text(item));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('messages are found by words, author, project and time', (
    tester,
  ) async {
    final rooms = _Searched()
      ..say('Plan the release')
      ..say('Plan the docs')
      ..say('Plan the tests')
      ..say('Lunch');
    await _open(tester, rooms);
    await tester.tap(_button);
    await settle(tester);
    // Nothing to look for yet.
    expect(rooms.searched, isEmpty);
    expect(find.text('Write something or choose a filter.'), findsOneWidget);
    await tester.enterText(_field, 'Pl');
    await tester.pump(const Duration(milliseconds: 100));
    await tester.enterText(_field, 'Plan');
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    // Once, after the last key.
    expect(rooms.searched, [
      {'text': 'Plan'},
    ]);
    // The newest first, and older ones on demand.
    expect(
      tester.getTopLeft(_found(3)).dy,
      lessThan(tester.getTopLeft(_found(2)).dy),
    );
    expect(_found(1), findsNothing);
    await tester.tap(find.byKey(const Key('management-room-search-more')));
    await settle(tester);
    expect(rooms.searched.last, {'text': 'Plan', 'beforeSequence': 2});
    expect(_found(1), findsOneWidget);

    await _choose(tester, 'author', 'Scout');
    expect(rooms.searched.last['author'], {'kind': 'bot', 'id': bot});
    await _choose(tester, 'author', 'You');
    expect(rooms.searched.last['author'], {'kind': 'user'});
    await _choose(tester, 'project', 'SITE');
    expect(rooms.searched.last['projectId'], 'site');
    await _choose(tester, 'time', 'Today');
    final now = DateTime.now();
    expect(
      DateTime.parse(rooms.searched.last['from'] as String).toLocal(),
      DateTime(now.year, now.month, now.day),
    );
    expect(rooms.searched.last.containsKey('until'), isFalse);

    rooms.refuse = true;
    await tester.enterText(_field, 'Lunch');
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    expect(find.text('The search did not work. Try again.'), findsOneWidget);
    // Escape leads back.
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    expect(_field, findsNothing);
    await close(tester);
  });

  testWidgets('a result opens with what it belongs to', (tester) async {
    for (final width in [760.0, 320.0]) {
      final rooms = _Searched()
        ..say('Plan the release')
        ..say('Lunch');
      await _open(tester, rooms, width: width);
      await tester.tap(_button);
      await settle(tester);
      await tester.enterText(_field, 'Plan');
      await tester.pump(const Duration(milliseconds: 300));
      await settle(tester);
      await tester.tap(_found(1));
      await tester.pumpAndSettle();
      expect(find.text('Related Messages'), findsOneWidget);
      await tester.tap(
        find.byKey(const ValueKey('management-related-message-1')),
      );
      await tester.pumpAndSettle();
      // Choosing it there goes to it in the chat.
      expect(_field, findsNothing);
      expect(find.text('Plan the release'), findsOneWidget);
      await tester.pump(const Duration(seconds: 3));
      await close(tester);
    }
  });

  testWidgets('messages behind the search stay unread', (tester) async {
    final rooms = _Searched()..say('Plan the release');
    await _open(tester, rooms);
    expect(rooms.unread, 0);
    await tester.tap(_button);
    await settle(tester);
    rooms
      ..say('Lunch')
      ..unread = 1;
    // The chat asks again after a while.
    await tester.pump(const Duration(seconds: 11));
    await settle(tester);
    expect(rooms.unread, 1);
    await tester.tap(_button);
    await settle(tester);
    expect(find.text('Lunch'), findsOneWidget);
    expect(rooms.unread, 0);
    await close(tester);
  });

  testWidgets('a pinned message stays above the others', (tester) async {
    final rooms = _Searched()
      ..say('Use Postgres')
      ..say('Ship on Friday')
      ..say('Ask the bank', project: 'site');
    await _open(tester, rooms);
    expect(_pins, findsNothing);
    await _menu(tester, 'Use Postgres', 'Pin Message');
    await _menu(tester, 'Ask the bank', 'Pin Message');
    expect(rooms.pinned, [
      {'messageId': 'message-1', 'pinned': true},
      {'messageId': 'message-3', 'pinned': true},
    ]);
    final line = find.descendant(
      of: _pins,
      matching: find.text('Ask the bank'),
    );
    expect(line, findsOneWidget);
    await tester.tap(_pins);
    await settle(tester);
    expect(
      find.byKey(const ValueKey('management-pin-message-1')),
      findsOneWidget,
    );
    await tester.tap(find.byTooltip('Unpin Message').first);
    await settle(tester);
    expect(rooms.pinned.last, {'messageId': 'message-3', 'pinned': false});
    await tester.tap(find.byKey(const ValueKey('management-pin-message-1')));
    await settle(tester);
    expect(find.byKey(const Key('management-room-pins-list')), findsNothing);
    await tester.pump(const Duration(seconds: 3));

    // Another project has pins of its own.
    await show(tester, 'SITE');
    expect(_pins, findsNothing);
    await show(tester, 'APP');
    rooms.refuse = true;
    await _menu(tester, 'Use Postgres', 'Unpin Message');
    expect(find.textContaining('could not be unpinned'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a phone searches too, an older Host offers nothing', (
    tester,
  ) async {
    await _open(tester, _Searched()..say('Plan'), width: 360, phone: true);
    expect(tester.getSize(_button).height, greaterThanOrEqualTo(40));
    await tester.tap(_button);
    await settle(tester);
    expect(_field, findsOneWidget);
    await close(tester);
    await _open(tester, _Searched(features: [])..say('Plan'));
    expect(_button, findsNothing);
    await close(tester);
  });
}
