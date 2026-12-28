import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/gestures.dart' show kSecondaryButton;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' hide main;

const other = 'eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee';

void main() {
  late Host host;
  late List<ManagementJson> saved;
  late String name;
  late bool pinned;

  ManagementJson row(
    String id,
    String title, {
    bool home = false,
    bool pin = false,
  }) => {
    ...host.view,
    'record': {
      ...managementJson(host.view['record']),
      'id': id,
      'title': title,
      'pinned': pin,
    },
    'bot': {'id': 'bot', 'name': name, 'home': home, 'lead': false},
  };

  setUp(() {
    host = Host();
    saved = [];
    name = 'Scout';
    pinned = false;
    host.answers['sessions'] = (_) => {
      'items': [
        row(id, name, home: true, pin: pinned),
        row(other, 'Fix the build'),
      ],
    };
    host.answers['updateSession'] = (request) {
      saved.add(request);
      name = request['title'] as String;
      pinned = request['pinned'] as bool;
      return row(id, name, home: true, pin: pinned);
    };
  });

  Future<void> open(WidgetTester tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 900,
            height: 560,
            child: ManagementAgentPanel(
              client: host.client,
              memory: host.memory,
              expanded: true,
              onClose: () {},
            ),
          ),
        ),
      ),
    );
    await wait(tester);
  }

  testWidgets('the list names the Bot of every chat', (tester) async {
    await open(tester);
    expect(find.text('Scout'), findsWidgets);
    expect(find.textContaining('Home Chat · '), findsOneWidget);
    expect(find.text('Scout · Fix the build'), findsOneWidget);
    expect(find.byIcon(Icons.push_pin), findsNothing);
    await tester.tapAt(
      tester.getCenter(find.textContaining('Home Chat · ')),
      buttons: kSecondaryButton,
    );
    await wait(tester);
    await tester.tap(find.text('Pin'));
    await wait(tester);
    expect(saved.single['title'], 'Scout');
    expect(saved.single['pinned'], true);
    expect(find.byIcon(Icons.push_pin), findsOneWidget);
    await close(tester);
  });

  test('a Host that names no Bot keeps the title of the chat', () {
    expect(managementRowBot({'record': <String, Object?>{}}), isEmpty);
  });
}
