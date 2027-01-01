import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_panel_test.dart' as chat;
import 'management_rooms_test.dart' hide main;

const _note = Key('management-offline-send-note');
const _send = Key('management-room-send');

IconButton _button(WidgetTester tester, Finder within) => tester.widget(
  find.descendant(of: within, matching: find.byType(IconButton)),
);

void main() {
  testWidgets(
    'a lost connection keeps what is being written in the group chat',
    (tester) async {
      final rooms = Rooms()
        ..say('Hello there', id: 'one')
        ..extra = {
          'features': ['attachments'],
        }
        ..host.memory.selectedRoom = '';
      await tester.pumpWidget(rooms.panel(pickFiles: () async => const []));
      await settle(tester);
      await tester.enterText(input, '@Scout fix the build');
      await settle(tester);
      final controller = tester.widget<TextField>(input).controller!;
      controller.selection = const TextSelection.collapsed(offset: 10);
      await settle(tester);
      final focus = tester.widget<TextField>(input).focusNode!;
      expect(focus.hasFocus, isTrue);
      expect(find.byKey(_note), findsNothing);

      await tester.pumpWidget(
        rooms.panel(pickFiles: () async => const [], connected: false),
      );
      await settle(tester);
      final field = tester.widget<TextField>(input);
      expect(field.controller, same(controller));
      expect(controller.text, '@Scout fix the build');
      expect(controller.selection.baseOffset, 10);
      expect(focus.hasFocus, isTrue);
      expect(find.text('Hello there'), findsOneWidget);
      expect(find.byKey(_note), findsOneWidget);
      expect(_button(tester, find.byKey(_send)).onPressed, isNotNull);
      expect(
        tester
            .widget<IconButton>(find.byKey(const Key('management-room-attach')))
            .onPressed,
        isNull,
      );
      // Typing goes on.
      await tester.enterText(input, '@Scout fix the build today');
      await settle(tester);

      await tester.pumpWidget(rooms.panel(pickFiles: () async => const []));
      await settle(tester);
      expect(controller.text, '@Scout fix the build today');
      expect(find.byKey(_note), findsNothing);
      expect(_button(tester, find.byKey(_send)).onPressed, isNotNull);
      // Nothing leaves by itself.
      expect(rooms.posted, isEmpty);
      await tester.tap(find.byKey(_send));
      await settle(tester);
      expect(rooms.posted.single['text'], contains('fix the build today'));
      await close(tester);
    },
  );

  testWidgets('a lost connection keeps the place and catches up afterwards', (
    tester,
  ) async {
    final rooms = Rooms()..host.memory.selectedRoom = '';
    for (var i = 0; i < 40; i++) {
      rooms.say('Message number $i', id: 'm$i');
    }
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.drag(find.text('Message number 39'), const Offset(0, 600));
    await tester.pumpAndSettle();
    final list = find
        .ancestor(
          of: find.textContaining('Message number').first,
          matching: find.byType(Scrollable),
        )
        .first;
    final shown = find.text('Message number 30');
    final top = tester.getTopLeft(shown).dy;

    await tester.pumpWidget(rooms.panel(connected: false));
    await settle(tester);
    // It stands where it was read, although a line was added below.
    expect(tester.getTopLeft(shown).dy, closeTo(top, 1));

    rooms.say('Sent while away', id: 'away');
    await tester.pumpWidget(rooms.panel());
    // The apps say so once the Host answers again.
    rooms.changes.add(null);
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(shown).dy, closeTo(top, 1));
    await tester.scrollUntilVisible(
      find.text('Sent while away'),
      200,
      scrollable: list,
    );
    expect(find.text('Sent while away'), findsOneWidget);
    await close(tester);
  });

  testWidgets('without permission there is no composer, online or not', (
    tester,
  ) async {
    final rooms = Rooms()
      ..say('Hello there', id: 'one')
      ..extra = {
        'features': ['attachments'],
      }
      ..host.memory.selectedRoom = '';
    for (final connected in [true, false]) {
      await tester.pumpWidget(
        rooms.panel(readOnly: true, connected: connected),
      );
      await settle(tester);
      expect(input, findsNothing);
      expect(find.byKey(_note), findsNothing);
    }
    await close(tester);
  });

  testWidgets('a chat keeps its composer and shows new words after the link', (
    tester,
  ) async {
    final f = chat.Fixture()..includeSavedMessage = true;
    const access = <String, Object?>{
      'enabled': true,
      'mode': 'control',
      'canControl': true,
      'canReview': true,
      'providers': <Object?>[],
    };
    await tester.pumpWidget(chat.panel(f, policy: access));
    await chat.settle(tester);
    final field = find.byKey(
      const ValueKey('management-agent-input-${chat.session}'),
    );
    await tester.enterText(field, 'Half a thought');
    await tester.pump();
    final pill = find.byKey(const ValueKey('management-quick-agent'));

    await tester.pumpWidget(chat.panel(f, policy: access, connected: false));
    await chat.settle(tester);
    expect(tester.widget<TextField>(field).enabled, isTrue);
    expect(find.text('Half a thought'), findsOneWidget);
    expect(find.text('Saved message survives'), findsOneWidget);
    expect(find.byKey(_note), findsOneWidget);
    expect(pill, findsOneWidget);
    expect(
      tester
          .widget<IconButton>(
            find.byWidgetPredicate(
              (widget) => widget is IconButton && widget.tooltip == 'Send',
            ),
          )
          .onPressed,
      isNull,
    );

    await tester.pumpWidget(chat.panel(f, policy: access));
    await chat.settle(tester);
    expect(find.text('Half a thought'), findsOneWidget);
    expect(find.text('Saved message survives'), findsOneWidget);
    expect(find.byKey(_note), findsNothing);
    expect(
      f.requests.where((r) => r.$1 == 'mobile.management.prompt'),
      isEmpty,
    );
    await chat.disposePanel(tester);
  });

  testWidgets('a lost connection alone is not reported as a failed load', (
    tester,
  ) async {
    final rooms = Rooms()..host.memory.selectedRoom = '';
    final answered = rooms.host.answers['roomMessages']!;
    rooms.host.answers['roomMessages'] = (_) => throw StateError('broken');
    final failed = find.textContaining('group chat could not be loaded');
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    expect(failed, findsOneWidget);

    await tester.pumpWidget(rooms.panel(connected: false));
    await settle(tester);
    expect(failed, findsNothing);

    // Still broken with a connection, so it is said again.
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    expect(failed, findsOneWidget);

    await tester.pumpWidget(rooms.panel(connected: false));
    rooms.host.answers['roomMessages'] = answered;
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    expect(failed, findsNothing);
    await close(tester);
  });

  testWidgets('a lost connection alone is not reported as a failed refresh', (
    tester,
  ) async {
    final f = chat.Fixture()..includeSavedMessage = true;
    const access = <String, Object?>{
      'enabled': true,
      'mode': 'control',
      'canControl': true,
      'canReview': true,
      'providers': <Object?>[],
    };
    final failed = find.textContaining('Cached history is read-only');
    await tester.pumpWidget(chat.panel(f, policy: access));
    await chat.settle(tester);
    f.failStatus = true;
    await chat.refresh(tester);
    await chat.settle(tester);
    expect(failed, findsOneWidget);

    await tester.pumpWidget(chat.panel(f, policy: access, connected: false));
    await chat.settle(tester);
    expect(failed, findsNothing);

    f.failStatus = false;
    await tester.pumpWidget(chat.panel(f, policy: access));
    await chat.settle(tester);
    expect(failed, findsNothing);
    expect(find.text('Saved message survives'), findsOneWidget);
    await chat.disposePanel(tester);
  });
}
