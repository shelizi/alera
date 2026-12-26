import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' show id;
import 'management_rooms_test.dart' hide main;

const pill = Key('management-lead-pill');
const agentField = Key('management-lead-agent');
const modelField = Key('management-lead-model');
const saveButton = Key('management-lead-save');

ManagementJson option(
  String id,
  String category,
  String current,
  List<String> values,
) => {
  'id': id,
  'name': id,
  'category': category,
  'currentValue': current,
  'options': [
    for (final value in values)
      {
        'value': value,
        'name': '${value[0].toUpperCase()}${value.substring(1)}',
      },
  ],
};

/// A lead of Claude Code that has reported what it offers.
Rooms withLead() => Rooms()
  ..leadSettings = {
    'id': bot,
    'name': 'Scout',
    'instructions': 'Be brief.',
    'provider': 'claude',
    'asksFirst': true,
    'archived': false,
    'chatId': id,
    'models': {'claude': 'Opus'},
    'choosesModel': true,
    'modelName': 'Opus',
    'effortName': 'Low',
  }
  ..options['claude'] = [
    option('model', 'model', 'opus', ['opus', 'haiku']),
    option('effort', 'thought_level', 'low', ['low', 'high']),
    option('mode', 'mode', 'ask', ['ask', 'plan']),
  ];

void main() {
  Future<void> open(
    WidgetTester tester,
    Rooms rooms, {
    bool phone = false,
  }) async {
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(
      rooms.panel(
        expanded: !phone,
        phone: phone,
        providers: ['claude', 'devin'],
      ),
    );
    await settle(tester);
  }

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.ensureVisible(finder);
    await settle(tester);
    await tester.tap(finder);
    await settle(tester);
    await settle(tester);
  }

  Future<void> openSettings(WidgetTester tester) =>
      tap(tester, find.byKey(const Key('management-room-lead')));

  testWidgets('the settings choose an Agent and one of many models', (
    tester,
  ) async {
    final rooms = withLead()
      ..options['devin'] = [
        option('model', 'model', 'swe-0', [
          for (var i = 0; i < 12; i++) 'swe-$i',
        ]),
      ];
    await open(tester, rooms);
    await openSettings(tester);
    expect(
      find.descendant(of: find.byKey(modelField), matching: find.text('Opus')),
      findsOneWidget,
    );
    await tap(tester, find.byKey(modelField));
    expect(find.byKey(const Key('management-choice-search')), findsNothing);
    await tap(
      tester,
      find.byKey(const ValueKey('management-lead-model-haiku')),
    );
    expect(find.text('Haiku'), findsOneWidget);

    // A model of the previous Agent is not kept.
    await tap(tester, find.byKey(agentField));
    await tap(
      tester,
      find.byKey(const ValueKey('management-lead-agent-devin')),
    );
    expect(find.text('Swe-0'), findsOneWidget);
    await tap(tester, find.byKey(modelField));
    await tester.enterText(
      find.byKey(const Key('management-choice-search')),
      'SWE-7',
    );
    await settle(tester);
    expect(
      find.byKey(const ValueKey('management-lead-model-swe-1')),
      findsNothing,
    );
    await tap(
      tester,
      find.byKey(const ValueKey('management-lead-model-swe-7')),
    );
    expect(find.text('Swe-7'), findsOneWidget);
    await tap(tester, find.byKey(saveButton));
    expect(rooms.saved.single, {
      'name': 'Scout',
      'instructions': 'Be brief.',
      'provider': 'devin',
      'asksFirst': true,
      'model': 'swe-7',
    });
    expect(rooms.asked.every((request) => request['load'] == null), isTrue);
    await close(tester);
  });

  testWidgets('unknown models load, fail and can be tried again', (
    tester,
  ) async {
    final rooms = withLead();
    final known = rooms.options.remove('claude')!;
    rooms.refuseOptions = true;
    await open(tester, rooms);
    await openSettings(tester);
    expect(
      find.text('The models could not be loaded. Try again.'),
      findsOneWidget,
    );
    rooms.refuseOptions = false;
    await tap(tester, find.byKey(const Key('management-lead-model-retry')));
    expect(find.text('Loading models…'), findsOneWidget);
    expect(rooms.asked.last['load'], isTrue);
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
    expect(rooms.asked.last.containsKey('load'), isFalse);
    expect(find.text('Loading models…'), findsOneWidget);

    // Answers for an Agent that is no longer chosen do not count.
    await tap(tester, find.byKey(agentField));
    await tap(
      tester,
      find.byKey(const ValueKey('management-lead-agent-devin')),
    );
    rooms.options['claude'] = known;
    await tester.pump(const Duration(seconds: 2));
    await settle(tester);
    expect(
      find.text('The models of this Agent load after you save.'),
      findsOneWidget,
    );
    expect(find.text('Agent Default'), findsOneWidget);
    rooms.options.remove('claude');
    await tap(tester, find.byKey(agentField));
    await tap(
      tester,
      find.byKey(const ValueKey('management-lead-agent-claude')),
    );
    expect(find.text('Loading models…'), findsOneWidget);
    rooms.options['claude'] = known;
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
    expect(find.text('Loading models…'), findsNothing);
    final asked = rooms.asked.length;
    await tester.pump(const Duration(seconds: 5));
    expect(rooms.asked, hasLength(asked));
    await tap(tester, find.byKey(saveButton));
    expect(rooms.saved.single.containsKey('model'), isFalse);
    await close(tester);
  });

  testWidgets('the button beside Send switches model, effort and Agent', (
    tester,
  ) async {
    final rooms = withLead();
    await open(tester, rooms);
    await tester.enterText(input, 'Not sent yet');
    Finder inPill(String text) =>
        find.descendant(of: find.byKey(pill), matching: find.text(text));
    expect(inPill('Opus'), findsOneWidget);
    expect(inPill('Low'), findsOneWidget);
    await tap(tester, find.byKey(pill));
    expect(find.byKey(const ValueKey('management-config-mode')), findsNothing);
    final effort = find.byKey(const ValueKey('management-config-effort'));
    await tester.tapAt(tester.getTopRight(effort) + const Offset(-4, 14));
    await settle(tester);
    expect(rooms.chosen.single, {'configId': 'effort', 'value': 'high'});
    expect(find.text('High'), findsOneWidget);

    // A refresh leaves the menu open.
    rooms.changes.add(null);
    await settle(tester);
    expect(effort, findsOneWidget);
    await tap(tester, find.text('Haiku'));
    expect(effort, findsNothing);
    expect(rooms.chosen.last, {'configId': 'model', 'value': 'haiku'});
    expect(inPill('Haiku'), findsOneWidget);

    rooms.refuse = true;
    await tap(tester, find.byKey(pill));
    await tap(tester, find.text('Opus'));
    expect(
      find.textContaining('The model could not be changed.'),
      findsOneWidget,
    );
    final devin = find.byKey(const ValueKey('management-agent-devin'));
    await tap(tester, find.byKey(pill));
    await tap(tester, devin);
    expect(
      find.textContaining('The lead could not be changed.'),
      findsOneWidget,
    );
    expect(inPill('Haiku'), findsOneWidget);
    rooms.refuse = false;
    await tap(tester, find.byKey(pill));
    await tap(tester, devin);
    expect(rooms.saved.last, {
      'name': 'Scout',
      'instructions': 'Be brief.',
      'provider': 'devin',
      'asksFirst': true,
    });
    expect(inPill('Devin'), findsOneWidget);
    expect(find.textContaining('could not be changed.'), findsNothing);
    expect(tester.widget<TextField>(input).controller!.text, 'Not sent yet');
    await close(tester);
  });

  testWidgets('the menu loads models only while it is open', (tester) async {
    final rooms = withLead();
    final known = rooms.options.remove('claude')!;
    await open(tester, rooms);
    expect(rooms.asked, isEmpty);
    await tap(tester, find.byKey(pill));
    expect(find.text('Loading models…'), findsOneWidget);
    await tester.tapAt(const Offset(4, 4));
    await settle(tester);
    final asked = rooms.asked.length;
    await tester.pump(const Duration(seconds: 3));
    expect(rooms.asked, hasLength(asked));
    await tap(tester, find.byKey(pill));
    rooms.options['claude'] = known;
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
    expect(find.text('Haiku'), findsOneWidget);
    await tester.tapAt(const Offset(4, 4));
    await settle(tester);
    rooms
      ..options.clear()
      ..refuseOptions = true;
    await tap(tester, find.byKey(pill));
    expect(
      find.text('The models could not be loaded. Try again.'),
      findsOneWidget,
    );
    await close(tester);
  });

  testWidgets('an older Host still switches the Agent', (tester) async {
    final rooms = withLead()..choosesModel = false;
    rooms.leadSettings!
      ..remove('choosesModel')
      ..remove('modelName')
      ..remove('effortName');
    await open(tester, rooms);
    await openSettings(tester);
    expect(find.byKey(agentField), findsOneWidget);
    expect(find.byKey(modelField), findsNothing);
    await tap(tester, find.text('Cancel'));
    expect(
      find.descendant(of: find.byKey(pill), matching: find.text('Claude Code')),
      findsOneWidget,
    );
    await tap(tester, find.byKey(pill));
    await tap(tester, find.byKey(const ValueKey('management-agent-devin')));
    expect(rooms.saved.single['provider'], 'devin');
    expect(rooms.asked, isEmpty);
    await close(tester);
  });

  testWidgets('the button is hidden when the lead does not answer', (
    tester,
  ) async {
    final rooms = withLead();
    await open(tester, rooms);
    final note = find.byKey(const Key('management-room-note'));
    await tap(tester, note);
    expect(find.byKey(pill), findsNothing);
    await tap(tester, note);
    expect(find.byKey(pill), findsOneWidget);
    await tester.enterText(input, '@cod');
    await settle(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(find.text('To: Codex'), findsOneWidget);
    expect(find.byKey(pill), findsNothing);
    await close(tester);
  });

  testWidgets('everything fits a narrow phone', (tester) async {
    tester.view.physicalSize = const Size(360, 640);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final rooms = withLead()
      ..leadSettings!['modelName'] = 'A Model with a Very Long Name'
      ..messages.clear();
    await open(tester, rooms, phone: true);
    await tester.enterText(input, 'Look at #app');
    await settle(tester);
    await tap(tester, find.text('APP').last);
    final send = tester.getRect(find.byKey(const Key('management-room-send')));
    final button = tester.getRect(find.byKey(pill));
    expect(button.right, lessThanOrEqualTo(send.left));
    expect(send.right, lessThanOrEqualTo(360));
    expect(find.text('Only a Note').hitTestable(), findsOneWidget);
    await tap(tester, find.byKey(pill));
    expect(find.text('Haiku').hitTestable(), findsOneWidget);
    await tester.tapAt(const Offset(4, 4));
    await settle(tester);
    await openSettings(tester);
    await tap(tester, find.byKey(modelField));
    final haiku = find.byKey(const ValueKey('management-lead-model-haiku'));
    expect(haiku.hitTestable(), findsOneWidget);
    await tap(tester, haiku);
    await tap(tester, find.byKey(saveButton));
    expect(rooms.saved.single['model'], 'haiku');
    expect(tester.takeException(), isNull);
    await close(tester);
  });
}
