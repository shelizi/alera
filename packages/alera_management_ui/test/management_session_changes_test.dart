import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' show Host, chat, close, id, wait;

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
}
