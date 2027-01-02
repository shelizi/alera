import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_message_links.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/foundation.dart' show kIsWeb;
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
            if (request['fuzzy'] == true)
              {
                ...message,
                'searchMatches': [
                  [
                    (message['text'] as String).indexOf(
                      request['text'] as String? ?? '',
                    ),
                    (message['text'] as String).indexOf(
                          request['text'] as String? ?? '',
                        ) +
                        (request['text'] as String? ?? '').length,
                  ],
                ],
              }
            else
              message,
      ];
      return {
        'messages': found.length > 2 ? found.sublist(found.length - 2) : found,
        'hasMore': found.length > 2,
      };
    };
    host.answers['setRoomSearchFuzzy'] = (request) {
      fuzzyRequests.add(request);
      fuzzySearch = request['enabled'] == true;
      _tell();
      return {'enabled': fuzzySearch};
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
  final fuzzyRequests = <ManagementJson>[];
  bool fuzzySearch = false;
  List<ManagementJson> pins = [];
  void _tell() => extra = {
    'features': _features,
    'fuzzySearch': fuzzySearch,
    'pins': pins,
    'showsRelations': true,
  };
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
  double height = 560,
  bool phone = false,
}) async {
  await tester.pumpWidget(rooms.panel(phone: phone));
  await settle(tester);
  await tester.tap(find.byKey(entrance));
  await settle(tester);
  await tester.pumpWidget(
    rooms.panel(width: width, height: height, phone: phone),
  );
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

  testWidgets('a result leads to its message, and the search is kept', (
    tester,
  ) async {
    // The usual surface of 600 px would cut the taller panel of the phone.
    tester.view
      ..physicalSize = const Size(800, 700)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    for (final phone in [false, true]) {
      final rooms = _Searched()
        ..say('Plan the release')
        ..say('Lunch');
      await _open(
        tester,
        rooms,
        width: phone ? 320 : 760,
        // The note that no Agent is ready and the send button of a phone take
        // 88 px, without which the jump button lies on the found message.
        height: phone ? 688 : 560,
        phone: phone,
      );
      await tester.tap(_button);
      await settle(tester);
      await tester.enterText(_field, 'Plan');
      await tester.pump(const Duration(milliseconds: 300));
      await settle(tester);
      await tester.tap(_found(1));
      await tester.pumpAndSettle();
      expect(find.text('Related Messages'), findsNothing);
      expect(_field, findsNothing);
      expect(find.text('Plan the release').hitTestable(), findsOneWidget);
      await tester.pump(const Duration(seconds: 3));

      final before = rooms.searched.length;
      await tester.tap(_button);
      await tester.pumpAndSettle();
      expect(tester.widget<TextField>(_field).controller!.text, 'Plan');
      expect(_found(1), findsOneWidget);
      expect(rooms.searched, hasLength(before));
      await close(tester);
    }
  });

  testWidgets('the results of new words are read from the top', (tester) async {
    final rooms = _Searched();
    for (var i = 0; i < 40; i++) {
      rooms.say('Plan $i');
    }
    rooms.host.answers['searchRoomMessages'] = (request) => {
      'messages': rooms.messages,
      'hasMore': false,
    };
    await _open(tester, rooms);
    await tester.tap(_button);
    await settle(tester);
    ScrollPosition position() => tester
        .state<ScrollableState>(
          find.descendant(
            of: find.byKey(const Key('management-room-search-results')),
            matching: find.byType(Scrollable),
          ),
        )
        .position;
    await tester.enterText(_field, 'Plan');
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    position().jumpTo(200);
    await tester.pump();
    await tester.enterText(_field, 'Pla');
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    expect(position().pixels, 0);
    await close(tester);
  });

  testWidgets('a very old message behind a filter is found, and it stays', (
    tester,
  ) async {
    final rooms = _Searched()..page = 20;
    rooms.say('Plan the garden', project: 'site');
    for (var i = 0; i < 300; i++) {
      rooms.say('Something else $i');
    }
    rooms.unread = 0;
    final read = rooms.host.answers['roomMessages']!;
    rooms.host.answers['roomMessages'] = (request) async {
      if (request['beforeSequence'] != null) {
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }
      return read(request);
    };
    await _open(tester, rooms);
    await show(tester, 'APP');
    await tester.tap(_button);
    await settle(tester);
    await _choose(tester, 'project', 'All Projects');
    await tester.enterText(_field, 'garden');
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    await tester.tap(_found(1));
    await tester.pump();
    expect(find.byKey(const Key('management-room-seeking')), findsOneWidget);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('management-room-seeking')), findsNothing);
    final there = find.text('Plan the garden');
    expect(there.hitTestable(), findsOneWidget);
    // The filter that hid it is gone.
    expect(find.text('All Projects'), findsOneWidget);
    final at = tester.getTopLeft(there);
    rooms
      ..say('Something new')
      ..changes.add(null);
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(there), at);
    await tester.pump(const Duration(seconds: 3));
    await close(tester);
  });

  testWidgets('a link in an answer leads to its message', (tester) async {
    final rooms = _Searched()..page = 20;
    rooms.say('Plan the garden', project: 'site');
    for (var i = 0; i < 100; i++) {
      rooms.say('Something else $i');
    }
    rooms.say(
      'It was [your plan](alera-message:message-1).',
      more: {'author': 'bot', 'authorId': bot, 'authorName': 'Scout'},
    );
    rooms.unread = 0;
    final there = find.text('Plan the garden');
    final jump = find.byKey(const Key('management-peek-jump'));
    // From a chat of a Bot.
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    ManagementMessageLinks.open(
      tester.element(
        find
            .descendant(
              of: find.byType(ManagementMessageLinks),
              matching: find.byType(Column),
            )
            .first,
      ),
      'message-1',
    );
    await tester.pumpAndSettle();
    await tester.tap(jump);
    await tester.pumpAndSettle();
    expect(there.hitTestable(), findsOneWidget);

    // From the group chat itself.
    await tester.tap(find.byTooltip('Jump to latest message'));
    await tester.pumpAndSettle();
    expect(there.hitTestable(), findsNothing);
    await tester.tapOnText(find.textRange.ofSubstring('your plan'));
    await tester.pumpAndSettle();
    await tester.tap(jump);
    await tester.pumpAndSettle();
    expect(there.hitTestable(), findsOneWidget);
    expect(
      find.text('The message could not be shown. Try again.'),
      findsNothing,
    );
    await tester.pump(const Duration(seconds: 3));
    await close(tester);
  });

  testWidgets('a result at the end stays while others are written', (
    tester,
  ) async {
    final rooms = _Searched();
    for (var i = 0; i < 30; i++) {
      rooms.say('Something else $i');
    }
    rooms
      ..say('Plan the garden')
      ..unread = 0;
    await _open(tester, rooms);
    await tester.tap(_button);
    await settle(tester);
    await tester.enterText(_field, 'garden');
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    await tester.tap(_found(31));
    await tester.pumpAndSettle();
    final there = find.text('Plan the garden');
    final at = tester.getTopLeft(there);
    for (var i = 0; i < 3; i++) {
      rooms
        ..say('New $i\n\nwith\n\nmany\n\nlines')
        ..changes.add(null);
      await tester.pumpAndSettle();
    }
    expect(tester.getTopLeft(there), at);
    await tester.pump(const Duration(seconds: 3));
    await close(tester);
  });

  testWidgets('a result that is newer than the messages here is read', (
    tester,
  ) async {
    final rooms = _Searched()..say('Lunch');
    await _open(tester, rooms);
    // Nothing told that it was written.
    rooms.say('Plan the garden');
    await tester.tap(_button);
    await settle(tester);
    await tester.enterText(_field, 'garden');
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    await tester.tap(_found(2));
    await tester.pumpAndSettle();
    expect(find.text('Plan the garden').hitTestable(), findsOneWidget);
    await tester.pump(const Duration(seconds: 3));
    await close(tester);
  });

  testWidgets('looking for a message can be given up and can fail', (
    tester,
  ) async {
    final rooms = _Searched()..page = 5;
    rooms.say('Plan the garden');
    for (var i = 0; i < 30; i++) {
      rooms.say('Something else $i');
    }
    rooms.unread = 0;
    await _open(tester, rooms);
    final read = rooms.host.answers['roomMessages']!;
    final wait = Completer<void>();
    var slow = false;
    rooms.host.answers['roomMessages'] = (request) {
      if (request['beforeSequence'] == null) return read(request);
      if (slow) return wait.future.then((_) => read({'beforeSequence': 27}));
      throw StateError('gone');
    };
    Future<void> look() async {
      await tester.tap(_button);
      await settle(tester);
      await tester.enterText(_field, 'garden');
      await tester.pump(const Duration(milliseconds: 300));
      await settle(tester);
      await tester.tap(_found(1));
      await settle(tester);
    }

    await look();
    expect(
      find.text('The message could not be shown. Try again.'),
      findsOneWidget,
    );
    slow = true;
    await look();
    expect(
      find.text('The message could not be shown. Try again.'),
      findsNothing,
    );
    await tester.tap(find.text('Cancel'));
    await settle(tester);
    expect(find.byKey(const Key('management-room-seeking')), findsNothing);
    wait.complete();
    await settle(tester);
    expect(find.text('Plan the garden'), findsNothing);
    await close(tester);
  });

  testWidgets('a project is found by typing, with the keyboard alone', (
    tester,
  ) async {
    final rooms = _Searched()..say('Plan');
    await _open(tester, rooms);
    final filter = find.byKey(const Key('management-room-project'));
    final search = find.byKey(const Key('management-project-search'));
    Future<void> press(LogicalKeyboardKey key) async {
      await tester.sendKeyEvent(key);
      await tester.pumpAndSettle();
    }

    await tester.tap(filter);
    await tester.pumpAndSettle();
    tester.testTextInput.enterText('si');
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('management-project-')), findsOneWidget);
    expect(find.byKey(const Key('management-project-app')), findsNothing);
    await tester.testTextInput.receiveAction(TextInputAction.search);
    await tester.pumpAndSettle();
    expect(search, findsNothing);
    expect(
      find.descendant(of: filter, matching: find.text('SITE')),
      findsOneWidget,
    );

    // It goes on from the chosen one.
    await tester.tap(filter);
    await tester.pumpAndSettle();
    await press(LogicalKeyboardKey.arrowUp);
    await tester.testTextInput.receiveAction(TextInputAction.search);
    await tester.pumpAndSettle();
    expect(
      find.descendant(of: filter, matching: find.text('APP')),
      findsOneWidget,
    );

    await tester.tap(filter);
    await tester.pumpAndSettle();
    await tester.enterText(search, 'nothing like it');
    await tester.pumpAndSettle();
    expect(find.text('No projects match your search.'), findsOneWidget);
    await press(LogicalKeyboardKey.escape);
    expect(search, findsNothing);
    expect(
      find.descendant(of: filter, matching: find.text('APP')),
      findsOneWidget,
    );
    await close(tester);
  });

  testWidgets('the keyboard of a phone does not cover the projects', (
    tester,
  ) async {
    final rooms = _Searched()..say('Plan');
    await _open(tester, rooms, width: 390, height: 740, phone: true);
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(390, 740);
    addTearDown(tester.view.reset);
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('management-room-more')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('management-room-project')));
    await tester.pumpAndSettle();
    // The list comes first, the keyboard only with a tap on the field.
    expect(tester.testTextInput.isVisible, isFalse);
    tester.view.viewInsets = const FakeViewPadding(bottom: 320);
    await tester.pumpAndSettle();
    final list = tester.getRect(
      find.byKey(const Key('management-project-list')),
    );
    expect(list.bottom, lessThanOrEqualTo(420));
    expect(list.height, greaterThanOrEqualTo(48 * 3));
    await tester.tap(find.byKey(const Key('management-project-site')));
    await tester.pumpAndSettle();
    expect(find.text('SITE'), findsOneWidget);
    await close(tester);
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

  testWidgets('Find in Room focuses and selects the query again', (
    tester,
  ) async {
    final rooms = _Searched()..say('Plan the release');
    rooms.host.memory.roomDraft = 'keep draft';
    await _open(tester, rooms);
    await tester.tap(find.byKey(const Key('management-room-input')));
    expect(ManagementRoomSearchShortcutScope.hasFocusedWidget, isTrue);
    expect(ManagementRoomSearchShortcutScope.invokeForFocusedWidget(), isTrue);
    await settle(tester);
    expect(_field, findsOneWidget);
    expect(tester.widget<TextField>(_field).focusNode!.hasFocus, isTrue);

    await tester.enterText(_field, 'Plan');
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    expect(ManagementRoomSearchShortcutScope.invokeForFocusedWidget(), isTrue);
    await settle(tester);
    expect(tester.widget<TextField>(_field).focusNode!.hasFocus, isTrue);
    expect(
      tester.widget<TextField>(_field).controller!.selection,
      const TextSelection(baseOffset: 0, extentOffset: 4),
    );

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    expect(_field, findsNothing);
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('management-room-input')))
          .focusNode!
          .hasFocus,
      isTrue,
    );
    expect(rooms.host.memory.roomDraft, 'keep draft');
    await close(tester);
  });

  testWidgets('a phone keyboard shortcut opens and focuses room search', (
    tester,
  ) async {
    await _open(tester, _Searched()..say('Plan'), phone: true);
    await tester.tap(find.byKey(const Key('management-room-input')));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await settle(tester);
    expect(_field, findsOneWidget);
    expect(tester.widget<TextField>(_field).focusNode!.hasFocus, isTrue);
    await tester.enterText(_field, 'Plan');
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await settle(tester);
    expect(
      tester.widget<TextField>(_field).controller!.selection,
      const TextSelection(baseOffset: 0, extentOffset: 4),
    );
    await close(tester);
  });

  testWidgets('fuzzy search remembers the switch and marks matching text', (
    tester,
  ) async {
    final rooms = _Searched(features: ['search', 'pins', 'fuzzySearch'])
      ..say('Plan the release');
    await _open(tester, rooms);
    await tester.tap(_button);
    await settle(tester);
    expect(
      tester
          .widget<FilterChip>(
            find.byKey(const Key('management-room-search-fuzzy')),
          )
          .selected,
      isFalse,
    );
    await tester.enterText(_field, 'Plan');
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-room-search-fuzzy')));
    await settle(tester);
    expect(rooms.fuzzyRequests, [
      {'enabled': true},
    ]);
    expect(rooms.searched.last['fuzzy'], isTrue);
    final rich = tester.widget<RichText>(
      find.descendant(
        of: _found(1),
        matching: find.byKey(const Key('management-room-search-result-text')),
      ),
    );
    expect(
      (rich.text as TextSpan).children!.first.style?.backgroundColor,
      isNotNull,
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    await tester.tap(_button);
    await settle(tester);
    expect(
      tester
          .widget<FilterChip>(
            find.byKey(const Key('management-room-search-fuzzy')),
          )
          .selected,
      isTrue,
    );
    await close(tester);
  });

  testWidgets('a search that did not reach older messages goes on', (
    tester,
  ) async {
    final rooms = _Searched(features: ['search', 'pins', 'fuzzySearch'])
      ..fuzzySearch = true
      ..say('Plan the release')
      ..say('Plan the docs');
    rooms._tell();
    ManagementJson page(List<ManagementJson> messages, [int? snapshot]) => {
      'messages': messages,
      'hasMore': snapshot != null,
      'searchLimited': snapshot != null,
      'searchSnapshot': ?snapshot,
      if (snapshot != null) 'nextSearchOffset': 0,
    };
    final asked = <ManagementJson>[];
    rooms.host.answers['searchRoomMessages'] = (request) {
      asked.add(request);
      return switch (request['searchSnapshot']) {
        null => page([], 40),
        40 => page([rooms.messages[1]], 20),
        _ => page([rooms.messages[0]]),
      };
    };
    await _open(tester, rooms);
    await tester.tap(_button);
    await settle(tester);
    await tester.enterText(_field, 'Plam');
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    final more = find.byKey(const Key('management-room-search-more'));
    final note = find.text('Older messages have not been searched yet.');
    expect(find.text('Nothing was found so far.'), findsOneWidget);
    expect(note, findsOneWidget);
    expect(find.text('Search Older Messages'), findsOneWidget);

    await tester.tap(more);
    await settle(tester);
    expect(asked.last['searchSnapshot'], 40);
    expect(asked.last['searchOffset'], 0);
    expect(_found(2), findsOneWidget);
    expect(note, findsOneWidget);

    await tester.tap(more);
    await settle(tester);
    expect(asked.last['searchSnapshot'], 20);
    // What comes from further back stands below.
    expect(
      tester.getTopLeft(_found(2)).dy,
      lessThan(tester.getTopLeft(_found(1)).dy),
    );
    expect(note, findsNothing);
    expect(more, findsNothing);
    await close(tester);
  });

  testWidgets('older messages without words come after the shown ones', (
    tester,
  ) async {
    final rooms = _Searched(features: ['search', 'pins', 'fuzzySearch'])
      ..fuzzySearch = true
      ..say('Plan the release')
      ..say('Plan the docs')
      ..say('Plan the tests');
    rooms._tell();
    await _open(tester, rooms);
    await tester.tap(_button);
    await settle(tester);
    await _choose(tester, 'author', 'You');
    expect(rooms.searched.last.containsKey('fuzzy'), isFalse);
    await tester.tap(find.byKey(const Key('management-room-search-more')));
    await settle(tester);
    expect(rooms.searched.last['beforeSequence'], 2);
    expect(_found(1), findsOneWidget);
    await close(tester);
  });

  testWidgets('a fuzzy switch that was not saved is told', (tester) async {
    final rooms = _Searched(features: ['search', 'pins', 'fuzzySearch'])
      ..say('Plan the release');
    final saves = rooms.host.answers['setRoomSearchFuzzy']!;
    rooms.host.answers['setRoomSearchFuzzy'] = (_) => throw StateError('gone');
    await _open(tester, rooms);
    await tester.tap(_button);
    await settle(tester);
    final chip = find.byKey(const Key('management-room-search-fuzzy'));
    final failed = find.byKey(const Key('management-room-search-fuzzy-failed'));
    expect(failed, findsNothing);
    await tester.tap(chip);
    await settle(tester);
    expect(failed, findsOneWidget);
    expect(tester.widget<FilterChip>(chip).selected, isFalse);

    rooms.host.answers['setRoomSearchFuzzy'] = saves;
    await tester.tap(chip);
    await settle(tester);
    expect(failed, findsNothing);
    expect(tester.widget<FilterChip>(chip).selected, isTrue);
    await close(tester);
  });

  testWidgets('escape closes the search from a filter button', (tester) async {
    final rooms = _Searched(features: ['search', 'pins', 'fuzzySearch'])
      ..say('Plan the release');
    await _open(tester, rooms);
    await tester.tap(_button);
    await settle(tester);
    final chip = find.byKey(const Key('management-room-search-fuzzy'));
    // Keyboard focus on the chip, as after choosing it without the mouse.
    Focus.of(
      tester.element(
        find.descendant(of: chip, matching: find.text('Fuzzy Search')),
      ),
    ).requestFocus();
    await tester.pump();
    expect(_field, findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    expect(_field, findsNothing);
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('management-room-input')))
          .focusNode!
          .hasFocus,
      isTrue,
    );
    await close(tester);
  });

  testWidgets('an older searchable Host hides fuzzy search', (tester) async {
    await _open(tester, _Searched(features: ['search'])..say('Plan'));
    await tester.tap(_button);
    await settle(tester);
    expect(find.byKey(const Key('management-room-search-fuzzy')), findsNothing);
    await close(tester);
  });

  testWidgets('a web keyboard shortcut focuses and selects room search', (
    tester,
  ) async {
    if (!kIsWeb) return;
    await _open(tester, _Searched()..say('Plan the release'));
    await tester.tap(find.byKey(const Key('management-room-input')));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await settle(tester);
    expect(_field, findsOneWidget);
    expect(tester.widget<TextField>(_field).focusNode!.hasFocus, isTrue);
    await tester.enterText(_field, 'Plan');
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await settle(tester);
    expect(
      tester.widget<TextField>(_field).controller!.selection,
      const TextSelection(baseOffset: 0, extentOffset: 4),
    );
    await close(tester);
  });
}
