import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

const pill = Key('management-worker-pill');
const search = ValueKey('management-model-search');

void main() {
  late Rooms rooms;
  late Map<String, Object?> models;
  late List<Object?> asked;

  setUp(() {
    asked = [];
    models = {
      'complete': true,
      'models': [
        {
          'id': 'gpt-5.5',
          'name': 'GPT-5.5',
          'efforts': ['low', 'xhigh'],
        },
        {
          'id': 'mini',
          'name': 'Mini',
          'efforts': ['low'],
        },
      ],
    };
    rooms = Rooms()
      ..start = {
        'agents': [
          {
            'id': 'mine',
            'name': 'Careful Codex',
            'agentType': 'codex',
            'saved': true,
            'choosesModel': true,
            'efforts': ['low', 'high', 'xhigh'],
          },
          {
            'id': 'installed:codex',
            'name': 'Codex',
            'agentType': 'codex',
            'saved': false,
            'choosesModel': true,
            'efforts': ['low', 'high', 'xhigh'],
          },
          {'id': 'plain', 'name': 'Old Host', 'agentType': 'codex'},
          {
            'id': 'amp',
            'name': 'Amp',
            'agentType': 'amp',
            'choosesModel': false,
            'efforts': ['low', 'ultra'],
          },
        ],
        'workspaces': [
          {'id': 'fix', 'name': 'fix', 'projectId': 'app', 'busy': false},
        ],
      };
    rooms.host.memory.selectedRoom = '';
    rooms.host.answers['roomAgentModels'] = (request) {
      asked.add(request['profileId']);
      if (rooms.refuse) throw StateError('no answer');
      return models;
    };
  });

  Future<void> start(
    WidgetTester tester,
    String name, {
    bool phone = false,
  }) async {
    await tester.pumpWidget(rooms.panel(phone: phone));
    await settle(tester);
    await tester.enterText(input, 'Fix the build @$name');
    await settle(tester);
  }

  Future<void> take(WidgetTester tester) async {
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
  }

  Future<void> send(WidgetTester tester) async {
    await tester.tap(find.byKey(const Key('management-room-send')));
    await settle(tester);
  }

  testWidgets('a model and a level are chosen for one start only', (
    tester,
  ) async {
    await start(tester, 'codex');
    // The same Agent is there with the profile of the user and without it.
    expect(find.text('Start a New Agent from Your Profile'), findsOneWidget);
    expect(find.text('Start a New Agent'), findsOneWidget);
    await tester.tap(find.text('Start a New Agent from Your Profile'));
    await settle(tester);
    expect(find.text('Default Model'), findsOneWidget);
    expect(asked, isEmpty);
    await tester.tap(find.byKey(pill));
    await tester.pumpAndSettle();
    expect(asked, ['mine']);
    final slider = find.byType(Slider);
    await tester.drag(slider, const Offset(300, 0));
    await tester.pumpAndSettle();
    await tester.tap(find.text('GPT-5.5'));
    await tester.pumpAndSettle();
    expect(slider, findsNothing);
    expect(find.text('gpt-5.5'), findsOneWidget);
    expect(find.text('Extra High'), findsOneWidget);

    rooms.refuse = true;
    await send(tester);
    expect(
      find.textContaining('does not take this model or thinking level'),
      findsOneWidget,
    );
    rooms.refuse = false;
    await tester.tap(find.text('Retry'));
    await settle(tester);
    expect(rooms.started, hasLength(2));
    expect(rooms.started[0], rooms.started[1]);
    expect(rooms.started[1]['profileId'], 'mine');
    expect(rooms.started[1]['model'], 'gpt-5.5');
    expect(rooms.started[1]['effort'], 'xhigh');

    // The next start is as the profile says.
    await tester.enterText(input, 'Another @careful');
    await settle(tester);
    await take(tester);
    expect(find.text('Default Model'), findsOneWidget);
    await send(tester);
    expect(rooms.started.last.containsKey('model'), isFalse);
    expect(rooms.started.last.containsKey('effort'), isFalse);
    await close(tester);
  });

  testWidgets('a level that the model does not take is dropped', (
    tester,
  ) async {
    await start(tester, 'careful');
    await take(tester);
    await tester.tap(find.byKey(pill));
    await tester.pumpAndSettle();
    await tester.drag(find.byType(Slider), const Offset(300, 0));
    await tester.pumpAndSettle();
    expect(find.text('Extra High'), findsWidgets);
    await tester.tap(find.text('Mini'));
    await tester.pumpAndSettle();
    expect(find.text('Extra High'), findsNothing);
    await send(tester);
    expect(rooms.started.single['model'], 'mini');
    expect(rooms.started.single.containsKey('effort'), isFalse);
    await close(tester);
  });

  testWidgets('another model can be written when the list may miss it', (
    tester,
  ) async {
    models['complete'] = false;
    await start(tester, 'careful');
    await take(tester);
    await tester.tap(find.byKey(pill));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(search), 'gpt-6');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Use gpt-6'));
    await tester.pumpAndSettle();
    await send(tester);
    expect(rooms.started.single['model'], 'gpt-6');
    await close(tester);
  });

  testWidgets('an Agent offers only what it takes', (tester) async {
    await start(tester, 'Old');
    await take(tester);
    expect(find.text('New: Old Host'), findsOneWidget);
    expect(find.byKey(pill), findsNothing);
    await tester.enterText(input, 'Fix @amp');
    await settle(tester);
    await take(tester);
    await tester.tap(find.byKey(pill));
    await tester.pumpAndSettle();
    expect(find.text('This Agent starts with its own model.'), findsOneWidget);
    expect(find.byType(Slider), findsOneWidget);
    expect(asked, isEmpty);
    await close(tester);
  });

  testWidgets('a phone chooses too, and hears when nothing was loaded', (
    tester,
  ) async {
    tester.view
      ..physicalSize = const Size(360, 720)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    rooms.refuse = true;
    await start(tester, 'codex', phone: true);
    await tester.tap(find.text('Start a New Agent'));
    await settle(tester);
    await tester.tap(find.byKey(pill));
    await tester.pumpAndSettle();
    expect(
      find.text('The models could not be loaded. Try again.'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    rooms.refuse = false;
    await tester.tap(find.byKey(pill));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Mini'));
    await tester.pumpAndSettle();
    await send(tester);
    expect(rooms.started.single['profileId'], 'installed:codex');
    expect(rooms.started.single['model'], 'mini');
    await close(tester);
  });
}
