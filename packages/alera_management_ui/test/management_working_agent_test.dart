import 'package:alera_management/alera_management.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' hide main;

/// An Agent that takes messages while it works, and reads them when it likes.
class Taking extends Host {
  Taking() {
    live['takesMore'] = true;
    live['unread'] = unread;
    answers['prompt'] = (request) {
      final text = request['text'] as String;
      asked.add(request);
      if (request['meanwhile'] == true) {
        if (refuseMeanwhile case final Object error?) throw error;
        unread.add({'id': 'waiting-${unread.length}', 'text': text});
        return {'accepted': true, 'waitingId': 'waiting'};
      }
      prompts.add(text);
      phase = 'running';
      turn = 'turn-${++turns}';
      events.add({'kind': 'userPrompt', 'text': text});
      return {'accepted': true, 'turnId': turn};
    };
  }

  final unread = <Object?>[];
  final asked = <ManagementJson>[];
  Object? refuseMeanwhile;

  List<Object?> get meanwhile => [
    for (final request in asked)
      if (request['meanwhile'] == true) request['text'],
  ];

  /// The Agent looked up from its work.
  void read() {
    for (final item in unread) {
      events.add({
        'kind': 'userPrompt',
        'text': managementJson(item)['text'],
        'joined': true,
      });
    }
    unread.clear();
  }
}

void main() {
  for (final phone in [false, true]) {
    testWidgets('a working Agent gets every message at once, phone $phone', (
      tester,
    ) async {
      final host = Taking();
      await tester.pumpWidget(chat(host, phone: phone));
      await wait(tester);
      await send(tester, 'first');
      await wait(tester);
      for (final text in ['second', 'third', 'fourth']) {
        await send(tester, text);
      }
      await wait(tester);
      expect(host.prompts, ['first']);
      expect(host.meanwhile, ['second', 'third', 'fourth']);
      // Nothing waits here, and what the Agent has cannot be taken back.
      expect(find.text('Queued'), findsNothing);
      expect(find.text('Given to the Agent, Not Read Yet'), findsOneWidget);
      expect(find.text('third'), findsOneWidget);
      host.read();
      await wait(tester);
      expect(find.text('Given to the Agent, Not Read Yet'), findsNothing);
      host
        ..say('done')
        ..end();
      await wait(tester);
      // They were read once, and are not sent again.
      expect(host.prompts, ['first']);
      expect(host.meanwhile, hasLength(3));
      await close(tester);
    });
  }

  testWidgets('a command waits for the turn and holds up nothing', (
    tester,
  ) async {
    final host = Taking();
    await tester.pumpWidget(chat(host));
    await wait(tester);
    for (final text in ['first', '/compact', 'third']) {
      await send(tester, text);
      await wait(tester);
    }
    expect(host.meanwhile, ['third']);
    expect(find.byTooltip('Edit Queued Message'), findsOneWidget);
    host
      ..read()
      ..end();
    await wait(tester);
    expect(host.prompts, ['first', '/compact']);
    await close(tester);
  });

  testWidgets('a message nobody answered for is not sent twice', (
    tester,
  ) async {
    final host = Taking()..refuseMeanwhile = StateError('connection lost');
    await tester.pumpWidget(chat(host));
    await wait(tester);
    await send(tester, 'first');
    await wait(tester);
    await send(tester, 'second');
    await wait(tester, 2000);
    expect(host.meanwhile, ['second']);
    expect(find.textContaining('are paused'), findsOneWidget);
    host.end();
    await wait(tester);
    expect(host.prompts, ['first']);
    await close(tester);
  });
}
