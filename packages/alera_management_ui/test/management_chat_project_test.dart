import 'package:alera_management/alera_management.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' hide main;

void main() {
  const tag = Key('management-project-tag');

  Host named({bool offered = true}) {
    final host = Host();
    if (offered) host.live['takesProject'] = true;
    host.answers['rooms'] = (_) => {
      'rooms': [
        for (final project in ['app', 'site'])
          {'projectId': project, 'name': project.toUpperCase(), 'unread': 0},
      ],
    };
    return host;
  }

  Iterable<ManagementJson> asked(Host host) =>
      host.requests.where((r) => r.$1 == 'prompt').map((r) => r.$2);

  testWidgets('a project chosen with # goes with one message', (tester) async {
    for (final phone in [false, true]) {
      final host = named();
      await tester.pumpWidget(chat(host, phone: phone));
      await wait(tester);
      await tester.tap(input);
      await tester.enterText(input, 'Look at #si');
      await wait(tester, 100);
      expect(find.text('# SITE'), findsOneWidget);
      expect(find.text('# APP'), findsNothing);
      await tester.tap(find.text('# SITE'));
      await tester.pump();
      expect(draft(tester), 'Look at ');
      expect(find.byKey(tag), findsOneWidget);
      await send(tester, 'Look at the build');
      await wait(tester);
      expect(asked(host).single['projectId'], 'site');
      expect(asked(host).single['text'], 'Look at the build');
      // The message says so, the next one is about nothing.
      expect(find.text('# SITE'), findsOneWidget);
      expect(find.byKey(tag), findsNothing);
      host.end();
      await wait(tester);
      await send(tester, 'And now?');
      await wait(tester);
      expect(asked(host).last.containsKey('projectId'), isFalse);
      await close(tester);
    }
  });

  testWidgets('it can be taken off and waits with a queued message', (
    tester,
  ) async {
    final host = named();
    await tester.pumpWidget(chat(host));
    await wait(tester);
    await tester.tap(input);
    Future<void> choose() async {
      await tester.enterText(input, '＃app');
      await wait(tester, 100);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();
      expect(find.byKey(tag), findsOneWidget);
      expect(host.prompts, isEmpty);
    }

    await choose();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pump();
    expect(find.byKey(tag), findsNothing);
    await choose();
    await tester.tap(find.byKey(tag));
    await tester.pump();
    expect(find.byKey(tag), findsNothing);

    host.phase = 'running';
    host.turn = 'other';
    await wait(tester);
    await choose();
    await tester.enterText(input, 'Then this');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expect(find.text('# APP Then this'), findsOneWidget);
    expect(find.byKey(tag), findsNothing);
    host.end();
    await wait(tester);
    expect(asked(host).single['projectId'], 'app');
    await close(tester);
  });

  testWidgets('an older Host is not asked', (tester) async {
    final host = named(offered: false);
    await tester.pumpWidget(chat(host));
    await wait(tester);
    await tester.tap(input);
    await tester.enterText(input, '#app');
    await wait(tester, 200);
    expect(host.requests.where((r) => r.$1 == 'rooms'), isEmpty);
    expect(find.text('# APP'), findsNothing);
    await close(tester);
  });
}
