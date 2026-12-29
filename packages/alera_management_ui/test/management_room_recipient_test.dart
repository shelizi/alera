import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

const _lead = 'eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee';

Rooms _withLead() {
  final rooms = Rooms()
    ..start = {
      'agents': [
        {'id': 'claude', 'name': 'Claude', 'agentType': 'claude'},
      ],
      'workspaces': [
        {'id': 'docs', 'name': 'docs', 'projectId': 'site', 'busy': false},
        {'id': 'fix', 'name': 'fix', 'projectId': 'app', 'busy': false},
      ],
    }
    ..leadSettings = {
      'id': _lead,
      'name': 'Lead',
      'provider': 'claude',
      'archived': false,
      'chatId': 'lead-chat',
    };
  final bots = rooms.host.answers['bots']!;
  rooms.host.answers['bots'] = (request) {
    final answer = bots(request) as ManagementJson;
    final scout = (answer['bots'] as List).first as Map;
    return {
      ...answer,
      'bots': [
        scout,
        {...scout, 'id': _lead, 'name': 'Lead'},
      ],
    };
  };
  return rooms;
}

final _send = find.byKey(const Key('management-room-send'));
final _to = find.textContaining('To: ');

void main() {
  Future<void> open(WidgetTester tester, Rooms rooms) async {
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel(expanded: false, phone: true));
    await settle(tester);
  }

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.tap(finder);
    await settle(tester);
    await settle(tester);
  }

  Future<void> name(WidgetTester tester, String typed, String offer) async {
    await tester.enterText(input, typed);
    await settle(tester);
    await tap(tester, find.text(offer).last);
  }

  String draft(WidgetTester tester) =>
      tester.widget<TextField>(input).controller!.text;

  testWidgets('a phone does not say that the lead gets it', (tester) async {
    final rooms = _withLead();
    await open(tester, rooms);
    expect(_to, findsNothing);
    // The tools follow the text directly.
    expect(
      tester.getTopLeft(_send).dy - tester.getBottomLeft(input).dy,
      lessThan(8),
    );
    await tester.enterText(input, 'Hello');
    await settle(tester);
    await tap(tester, _send);
    expect(rooms.posted.single['text'], 'Hello');
    expect(rooms.posted.single['target'], isNull);
    await close(tester);
  });

  testWidgets('the chosen Bot stands in the text and gets the message', (
    tester,
  ) async {
    final rooms = _withLead();
    await open(tester, rooms);
    await name(tester, '@sco', 'Scout');
    expect(draft(tester), '@Scout ');
    expect(_to, findsNothing);
    // The name alone is no message.
    await tap(tester, _send);
    expect(rooms.posted, isEmpty);
    await tester.enterText(input, '@Scout Look at it');
    await settle(tester);
    await tap(tester, _send);
    expect(rooms.posted.single['text'], 'Look at it');
    expect(rooms.posted.single['target'], {'kind': 'bot', 'id': bot});
    expect(draft(tester), isEmpty);
    // The next one goes to the lead again.
    await tester.enterText(input, 'And now');
    await settle(tester);
    await tap(tester, _send);
    expect(rooms.posted.last['target'], isNull);
    await close(tester);
  });

  testWidgets('deleting the name sends to the lead again', (tester) async {
    final rooms = _withLead();
    await open(tester, rooms);
    await name(tester, 'Look @sco', 'Scout');
    expect(draft(tester), 'Look @Scout ');
    await tester.enterText(input, 'Look @Scou');
    await settle(tester);
    expect(draft(tester), 'Look ');
    await tap(tester, _send);
    expect(rooms.posted.single['text'], 'Look');
    expect(rooms.posted.single['target'], isNull);
    await close(tester);
  });

  testWidgets('an answer names whoever gets it and can be left', (
    tester,
  ) async {
    final rooms = _withLead()..report('Build fixed');
    await open(tester, rooms);
    await tap(tester, find.byIcon(Icons.reply).first);
    expect(draft(tester), '@Codex ');
    expect(find.text('↪ Build fixed'), findsOneWidget);
    await tester.enterText(input, '@Codex Why');
    await settle(tester);
    await tap(tester, find.byTooltip('Remove Recipient'));
    expect(draft(tester), 'Why');
    expect(find.text('↪ Build fixed'), findsNothing);

    // Without the name it stays an answer, which the lead gets.
    await tap(tester, find.byIcon(Icons.reply).first);
    expect(draft(tester), '@Codex Why');
    await tester.enterText(input, '@Code Why');
    await settle(tester);
    expect(find.text('↪ Build fixed'), findsOneWidget);
    await tap(tester, _send);
    expect(rooms.posted.single['replyTo'], 'message-1');
    expect(rooms.posted.single['target'], {'kind': 'bot', 'id': _lead});
    expect(rooms.posted.single['text'], 'Why');
    await close(tester);
  });

  testWidgets('a new Agent and a project are still told', (tester) async {
    final rooms = _withLead();
    await open(tester, rooms);
    await name(tester, 'Look #ap', 'APP');
    expect(find.text('# APP'), findsOneWidget);
    expect(_to, findsNothing);
    await tap(tester, find.text('# APP'));
    expect(find.text('# APP'), findsNothing);

    await name(tester, '@cla', 'Claude');
    expect(draft(tester), '@Claude ');
    expect(find.text('New: Claude'), findsOneWidget);
    expect(find.text('Choose a Worktree'), findsOneWidget);
    await tester.enterText(input, '@Claud ');
    await settle(tester);
    expect(find.text('New: Claude'), findsNothing);
    expect(find.text('Choose a Worktree'), findsNothing);
    await close(tester);
  });

  testWidgets('without a lead a phone says that nobody is asked', (
    tester,
  ) async {
    final rooms = Rooms()..settings = false;
    await open(tester, rooms);
    expect(find.text('Note: nobody is asked to act'), findsOneWidget);
    await name(tester, '@sco', 'Scout');
    expect(find.text('Note: nobody is asked to act'), findsNothing);
    expect(draft(tester), '@Scout ');
    await close(tester);
  });

  testWidgets('a wide window keeps the name beside the text', (tester) async {
    final rooms = _withLead();
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    expect(find.text('To: Lead'), findsOneWidget);
    await tester.enterText(input, 'Look @sco');
    await settle(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(draft(tester), 'Look ');
    expect(find.text('To: Scout'), findsOneWidget);
    await close(tester);
  });
}
