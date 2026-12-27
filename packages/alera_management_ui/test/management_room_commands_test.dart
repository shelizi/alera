import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

const _lead = 'eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee';

/// The lead and Scout, whose Agents know different commands.
class _Commands extends Rooms {
  _Commands({bool offered = true}) {
    extra = {
      'features': [if (offered) 'commands'],
    };
    leadSettings = {
      'id': _lead,
      'name': 'Lead',
      'provider': 'claude',
      'archived': false,
      'chatId': 'lead-chat',
    };
    final bots = host.answers['bots']!;
    host.answers['bots'] = (request) {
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
    host.answers['roomCommands'] = (request) {
      asked.add(request);
      final names = request['botId'] == _lead
          ? ['compact', 'review', 'preview']
          : ['deploy'];
      return {
        'commands': [
          for (final name in names)
            {'name': name, 'description': 'Does $name', 'hint': ''},
        ],
      };
    };
  }
}

Future<_Commands> _open(WidgetTester tester, {bool offered = true}) async {
  final rooms = _Commands(offered: offered)..report('Build fixed');
  await tester.pumpWidget(rooms.panel());
  await settle(tester);
  await tester.tap(find.byKey(entrance));
  await settle(tester);
  return rooms;
}

String _draft(WidgetTester tester) =>
    tester.widget<TextField>(input).controller!.text;

void main() {
  testWidgets('a slash lists the commands of the lead and sends them as is', (
    tester,
  ) async {
    final rooms = await _open(tester);
    await tester.enterText(input, 'Do /re');
    await settle(tester);
    expect(rooms.asked, isEmpty);

    await tester.enterText(input, '/');
    await settle(tester);
    expect(find.text('/compact'), findsOneWidget);
    await tester.enterText(input, '/r');
    await settle(tester);
    await tester.enterText(input, '/re');
    await settle(tester);
    // Read once, not with every key. Names that begin with it come first.
    expect(rooms.asked.map((request) => request['botId']), [_lead]);
    expect(
      tester.getTopLeft(find.text('/review')).dy,
      lessThan(tester.getTopLeft(find.text('/preview')).dy),
    );
    expect(find.text('/compact'), findsNothing);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(_draft(tester), '/review ');
    expect(find.text('/review'), findsNothing);
    expect(rooms.posted, isEmpty);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted.single['text'], '/review');

    // A complete command is sent with the first Enter.
    await tester.enterText(input, '/compact');
    await settle(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted.last['text'], '/compact');
    // Escape hides the list until something else is written.
    await tester.enterText(input, '/pre');
    await settle(tester);
    expect(find.text('/preview'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    expect(find.text('/preview'), findsNothing);
    expect(_draft(tester), '/pre');
    await close(tester);
  });

  testWidgets('another recipient brings its own commands, a worker none', (
    tester,
  ) async {
    final rooms = await _open(tester);
    await tester.enterText(input, '@sco');
    await settle(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    await tester.enterText(input, '/');
    await settle(tester);
    expect(find.text('/deploy'), findsOneWidget);
    expect(find.text('/review'), findsNothing);
    // Without a recipient the lead gets it, and the text stays.
    await tester.tap(find.byTooltip('Remove Recipient'));
    await settle(tester);
    expect(find.text('/deploy'), findsNothing);
    expect(find.text('/review'), findsOneWidget);
    expect(rooms.asked.map((request) => request['botId']), [bot, _lead]);

    // The arrow answers the worker, whose commands nobody knows.
    await tester.tap(arrow.first);
    await settle(tester);
    expect(find.text('To: Codex'), findsOneWidget);
    expect(find.text('/review'), findsNothing);
    await tester.enterText(input, '/clear');
    await settle(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted.single['text'], '/clear');
    expect(rooms.asked, hasLength(2));
    await close(tester);
  });

  testWidgets('a Host without commands is not asked for them', (tester) async {
    final rooms = await _open(tester, offered: false);
    await tester.enterText(input, '/re');
    await settle(tester);
    expect(rooms.asked, isEmpty);
    expect(find.text('/review'), findsNothing);
    await close(tester);
  });
}
