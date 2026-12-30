import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/widgets.dart' show AppLifecycleState;
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' show Host, chat, close, id, wait;

int _listReads(Host host) =>
    host.requests.where((request) => request.$1 == 'sessions').length;

const _other = 'cccccccc-cccc-4ccc-8ccc-cccccccccccc';

int _statusPolls(Host host) =>
    host.requests.where((request) => request.$1 == 'sessionStatus').length;

void main() {
  testWidgets(
    'ready chat refreshes immediately for its own change event and ignores other chats',
    (tester) async {
      final changes = StreamController<String?>.broadcast();
      addTearDown(changes.close);
      final host = Host()..say('Initial ready reply.');

      await tester.pumpWidget(
        chat(
          host,
          platform: ManagementChatPlatform(sessionChanges: changes.stream),
        ),
      );
      await wait(tester, 1500);
      expect(find.text('Initial ready reply.'), findsOneWidget);

      final beforeOther = _statusPolls(host);
      changes.add('cccccccc-cccc-4ccc-8ccc-cccccccccccc');
      await wait(tester, 200);
      expect(_statusPolls(host), beforeOther);

      host.say(' External message.');
      final beforeOwn = _statusPolls(host);
      changes.add(id);
      await wait(tester, 100);
      expect(_statusPolls(host), greaterThan(beforeOwn));
      await wait(tester, 800);
      expect(
        find.text('Initial ready reply. External message.'),
        findsOneWidget,
      );

      host.say(' Reconnect message.');
      final beforeReconnect = _statusPolls(host);
      changes.add(null);
      await wait(tester, 100);
      expect(_statusPolls(host), greaterThan(beforeReconnect));
      await wait(tester, 800);
      expect(
        find.text('Initial ready reply. External message. Reconnect message.'),
        findsOneWidget,
      );

      await close(tester);
      final afterClose = _statusPolls(host);
      changes.add(id);
      changes.add(null);
      await wait(tester, 500);
      expect(_statusPolls(host), afterClose);
    },
  );

  testWidgets('ready chat still refreshes via 1.8s fallback without events', (
    tester,
  ) async {
    final host = Host()..say('Ready baseline.');

    await tester.pumpWidget(chat(host));
    await wait(tester, 1500);
    expect(find.text('Ready baseline.'), findsOneWidget);

    host.say(' Fallback update.');
    await wait(tester, 2200);
    expect(find.text('Ready baseline. Fallback update.'), findsOneWidget);

    await close(tester);
  });

  testWidgets('an idle chat of a Host that announces changes is left alone', (
    tester,
  ) async {
    final changes = StreamController<String?>.broadcast();
    addTearDown(changes.close);
    final host = Host()
      ..announces = true
      ..say('Quiet.');
    await tester.pumpWidget(
      chat(
        host,
        platform: ManagementChatPlatform(sessionChanges: changes.stream),
      ),
    );
    await wait(tester, 1500);
    final before = host.requests.length;
    await wait(tester, 10000);
    expect(host.requests.length, before);

    host.say(' Told.');
    changes.add(id);
    await wait(tester, 900);
    expect(find.text('Quiet. Told.'), findsOneWidget);

    // Nobody told about this one.
    host.say(' Found.');
    await wait(tester, 16000);
    expect(find.text('Quiet. Told. Found.'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a Host that announces nothing is asked as before', (
    tester,
  ) async {
    final changes = StreamController<String?>.broadcast();
    addTearDown(changes.close);
    final host = Host()..say('Old Host.');
    await tester.pumpWidget(
      chat(
        host,
        platform: ManagementChatPlatform(sessionChanges: changes.stream),
      ),
    );
    await wait(tester, 1500);
    final before = _statusPolls(host);
    await wait(tester, 6000);
    expect(_statusPolls(host), greaterThanOrEqualTo(before + 3));
    await close(tester);
  });

  testWidgets('an app without the notices asks as before', (tester) async {
    final host = Host()
      ..announces = true
      ..say('No notices.');
    await tester.pumpWidget(chat(host));
    await wait(tester, 1500);
    final before = _statusPolls(host);
    await wait(tester, 6000);
    expect(_statusPolls(host), greaterThanOrEqualTo(before + 3));
    await close(tester);
  });

  testWidgets('an open proposal is still followed closely', (tester) async {
    final changes = StreamController<String?>.broadcast();
    addTearDown(changes.close);
    final host = Host()
      ..announces = true
      ..live['pendingApprovals'] = 1
      ..say('A proposal.');
    await tester.pumpWidget(
      chat(
        host,
        platform: ManagementChatPlatform(sessionChanges: changes.stream),
      ),
    );
    await wait(tester, 1500);
    final before = _statusPolls(host);
    await wait(tester, 6000);
    expect(_statusPolls(host), greaterThanOrEqualTo(before + 3));
    await close(tester);
  });

  testWidgets('a change of another chat reads the list again', (tester) async {
    final changes = StreamController<String?>.broadcast();
    addTearDown(changes.close);
    final host = Host()
      ..announces = true
      ..say('This chat.');
    await tester.pumpWidget(
      chat(
        host,
        platform: ManagementChatPlatform(sessionChanges: changes.stream),
      ),
    );
    await wait(tester, 5000);
    final before = _listReads(host);
    // Several in a row still lead to one reading.
    for (var i = 0; i < 4; i++) {
      changes.add(_other);
      await wait(tester, 300);
    }
    await wait(tester, 1000);
    expect(_listReads(host), before + 1);
    await wait(tester, 5000);
    expect(_listReads(host), before + 1);
    await close(tester);
  });

  testWidgets('an app that comes back looks at once', (tester) async {
    final changes = StreamController<String?>.broadcast();
    addTearDown(changes.close);
    final host = Host()
      ..announces = true
      ..say('Before.');
    await tester.pumpWidget(
      chat(
        host,
        platform: ManagementChatPlatform(sessionChanges: changes.stream),
      ),
    );
    await wait(tester, 5000);
    tester.binding
      ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
      ..handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    final before = _statusPolls(host);
    tester.binding
      ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
      ..handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await wait(tester, 200);
    expect(_statusPolls(host), greaterThan(before));
    await close(tester);
  });
}
