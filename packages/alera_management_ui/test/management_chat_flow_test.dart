import 'dart:async';
import 'dart:convert';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

const id = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa';
const generation = 'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb';
final input = find.byKey(const ValueKey('management-agent-input-$id'));

/// A small Host that runs one turn at a time.
class Host {
  String phase = 'ready';
  String? turn;
  int? elapsed;
  int turns = 0;
  bool refusePrompt = false;
  bool failStart = false;
  Completer<void>? holdPrompt;
  final events = <ManagementJson>[];
  final prompts = <String>[];
  final requests = <(String, ManagementJson)>[];
  final live = <String, Object?>{};

  /// Whether it promises to tell about every change.
  bool announces = false;

  /// What the Host says of the cache of this conversation.
  Object? cache;
  int epoch = 0;

  /// Answers of a test, by method.
  final answers = <String, FutureOr<ManagementJson> Function(ManagementJson)>{};
  final memory = ManagementSessionMemory()..selectedId = id;

  ManagementJson get view => {
    'record': {
      'id': id,
      'title': 'Chat',
      'provider': provider,
      'revision': 1,
      'pinned': false,
      'archived': false,
      'nativeSessionBound': true,
      'launchAttempted': true,
      'historyEpoch': epoch,
    },
    'chatVersion': 1,
    if (announces) 'changesAnnounced': true,
    'live': {
      'phase': phase,
      if (phase != 'stopped') 'generation': generation,
      'managementSessionId': id,
      'latestCursor': events.length,
      'historySavedThroughCursor': 0,
      'pendingApprovals': 0,
      'turnId': turn,
      'turnElapsedMs': elapsed,
      ...live,
    },
    'canResume': true,
    'recoveryRequired': false,
    'cache': ?cache,
  };

  void say(String text) => events.add({
    'kind': 'update',
    'update': {
      'sessionUpdate': 'agent_message_chunk',
      'content': {'type': 'text', 'text': text},
    },
  });
  void call(String name, String status) => events.add({
    'kind': 'update',
    'update': {
      'sessionUpdate': 'tool_call',
      'toolCallId': name,
      'title': name,
      'status': status,
      'kind': 'execute',
    },
  });
  void end([String reason = 'end_turn']) {
    events.add({
      'kind': 'promptFinished',
      'stopReason': reason,
      'elapsedMs': 5000,
    });
    phase = 'ready';
    turn = null;
    elapsed = null;
  }

  String provider = 'claude';

  late final client = ManagementAgentClient.mobile((method, payload, _) async {
    requests.add((method.split('.').last, payload));
    if (answers[method.split('.').last] case final answer?) {
      // A copy, as it comes from the wire.
      return managementJson(jsonDecode(jsonEncode(await answer(payload))));
    }
    switch (method.split('.').last) {
      case 'rewindSession':
        events.removeRange((payload['cursor'] as int) - 1, events.length);
        epoch++;
        phase = 'stopped';
        return view;
      case 'preferences':
        return {
          'preferences': {
            'mcpEnabled': true,
            'adapterPaths': <String, Object?>{},
          },
        };
      case 'providers':
        return {
          'items': [
            for (final provider in ['claude', 'devin'])
              {'provider': provider, 'available': true},
          ],
        };
      case 'switchAgent':
        provider = payload['provider'] as String;
        phase = 'stopped';
        return view;
      case 'forkBotSession':
        return view;
      case 'uploadAttachment':
        return {
          'id': payload['uploadId'],
          'name': payload['name'],
          'image': false,
        };
      case 'toolDetail':
        return {
          'toolCallId': payload['toolCallId'],
          'detail': {
            'input': 'the input',
            'output': 'the output',
            'truncated': false,
            'diffs': [
              {
                'path': 'src/a.dart',
                'added': 2,
                'removed': 1,
                'patch': '@@ -1 +1,2 @@\n-old\n+new\n+more',
              },
            ],
          },
        };
      case 'sessions':
        return {
          'items': [view],
        };
      case 'sessionStatus':
        return view;
      case 'startSession':
        if (failStart) throw StateError('no adapter');
        phase = 'ready';
        return {'managementSessionId': id, 'generation': generation};
      case 'cancel':
        end('cancelled');
        return {'accepted': true};
      case 'prompt':
        await holdPrompt?.future;
        if (refusePrompt) throw StateError('lost');
        final text = payload['text'] as String;
        prompts.add(text);
        phase = 'running';
        turn = 'turn-${++turns}';
        elapsed = 0;
        events.add({
          'kind': 'userPrompt',
          'text': text,
          if (payload['projectId'] case final String project)
            'project': {'id': project, 'name': project.toUpperCase()},
          if (payload['attachments'] case final List<Object?> files)
            'attachments': [
              for (final file in files) {'name': 'sent', ...file! as Map},
            ],
        });
        return {'accepted': true, 'turnId': turn};
      case 'sessionHistory':
        return {
          'managementSessionId': id,
          'items': <Object?>[],
          'nextBeforeSequence': null,
          'latestSequence': null,
          'hasOlder': false,
          'historyPruned': false,
          'nextSequence': payload['afterSequence'] ?? 0,
          'hasMore': false,
        };
      case 'events':
        final after = payload['afterCursor'] as int? ?? 0;
        return {
          'generation': generation,
          'items': [
            for (var i = after; i < events.length; i++)
              {'cursor': i + 1, 'event': events[i]},
          ],
          'historyGap': false,
          'firstCursor': 1,
          'nextCursor': events.length,
          'latestCursor': events.length,
          'hasMore': false,
        };
    }
    throw StateError('Unexpected request: $method');
  });
}

Widget chat(
  Host host, {
  bool phone = false,
  bool? touch,
  double width = 900,
  ManagementChatPlatform platform = const ManagementChatPlatform(),
}) => MaterialApp(
  home: ManagementLocaleScope(
    locale: const Locale('en'),
    child: Scaffold(
      body: Center(
        child: SizedBox(
          width: width,
          height: 560,
          child: ManagementAgentPanel(
            client: host.client,
            memory: host.memory,
            mobileAccess: phone
                ? const {
                    'enabled': true,
                    'mode': 'control',
                    'canControl': true,
                    'canReview': false,
                    'providers': ['claude'],
                  }
                : null,
            touch: touch,
            onlySessionId: id,
            platform: platform,
            onClose: () {},
          ),
        ),
      ),
    ),
  ),
);

Future<void> wait(WidgetTester tester, [int milliseconds = 800]) async {
  for (var i = 0; i < milliseconds; i += 50) {
    await tester.pump(const Duration(milliseconds: 50));
  }
}

Future<void> send(WidgetTester tester, String text) async {
  await tester.enterText(input, text);
  await tester.pump();
  await tester.tap(find.byIcon(Icons.arrow_upward));
  await tester.pump();
}

String draft(WidgetTester tester) =>
    tester.widget<TextField>(input).controller!.text;

Future<void> close(WidgetTester tester) async {
  expect(tester.takeException(), isNull);
  await tester.pumpWidget(const SizedBox.shrink());
  await tester.pump();
}

void main() {
  testWidgets('a message appears at once and the turn shows its progress', (
    tester,
  ) async {
    final host = Host()..holdPrompt = Completer<void>();
    await tester.pumpWidget(chat(host));
    await wait(tester);
    await send(tester, 'Check the build');
    expect(draft(tester), isEmpty);
    expect(find.text('Check the build'), findsOneWidget);
    expect(find.text('Sending…'), findsOneWidget);
    host.holdPrompt!.complete();
    await wait(tester);
    expect(find.text('Sending…'), findsNothing);
    expect(find.text('Check the build'), findsOneWidget);
    expect(find.text('Working…'), findsOneWidget);
    expect(find.byTooltip('Cancel turn'), findsOneWidget);
    host.call('cargo build', 'in_progress');
    await wait(tester, 300);
    expect(find.text('cargo build'), findsOneWidget);
    expect(find.text('Working…'), findsOneWidget);
    host
      ..call('cargo build', 'completed')
      ..say('All green.')
      ..end();
    await wait(tester);
    expect(find.text('Worked for 5s'), findsOneWidget);
    expect(find.text('All green.'), findsOneWidget);
    expect(find.text('cargo build'), findsNothing);
    await tester.tap(find.text('Worked for 5s'));
    await tester.pump();
    expect(find.text('cargo build'), findsOneWidget);
    // Bubble at the right, answer in the same centered column.
    final bubble = tester.getRect(find.text('Check the build'));
    final answer = tester.getRect(find.text('All green.'));
    expect(bubble.left, greaterThan(answer.left + 200));
    expect(find.text('You'), findsNothing);
    expect(find.text('Agent'), findsNothing);
    await close(tester);
  });

  testWidgets('an arriving answer is revealed evenly and stays in view', (
    tester,
  ) async {
    final host = Host();
    await tester.pumpWidget(chat(host));
    await wait(tester);
    await send(tester, 'Explain');
    await wait(tester);
    final paragraphs = [
      for (var i = 0; i < 60; i++) 'Paragraph $i of a long answer.',
    ];
    final controller = tester
        .widget<CustomScrollView>(
          find.byKey(const ValueKey('management-history-$id')),
        )
        .controller!;
    host.say(paragraphs.join('\n\n'));
    var growing = 0;
    var extent = 0.0;
    for (var i = 0; i < 40; i++) {
      await tester.pump(const Duration(milliseconds: 50));
      expect(controller.position.extentAfter, lessThan(1));
      if (controller.position.maxScrollExtent > extent + 1) growing++;
      extent = controller.position.maxScrollExtent;
    }
    expect(growing, greaterThan(4));
    expect(find.text(paragraphs.last), findsOneWidget);
    // Reading back stops the following until the reader asks for the end.
    controller.jumpTo(controller.position.pixels - 400);
    await tester.pump();
    final reading = controller.position.pixels;
    host.say('\n\nOne more thing.');
    await wait(tester);
    expect(controller.position.pixels, closeTo(reading, 1));
    await tester.tap(find.byTooltip('Jump to latest message'));
    await wait(tester, 200);
    expect(controller.position.extentAfter, lessThan(1));
    expect(find.text('One more thing.'), findsOneWidget);
    expect(find.byTooltip('Jump to latest message'), findsNothing);
    await close(tester);
  });

  testWidgets('follow-ups wait their turn, pause after a stop, and resume', (
    tester,
  ) async {
    final host = Host();
    await tester.pumpWidget(chat(host));
    await wait(tester);
    await send(tester, 'first');
    await wait(tester);
    for (final text in ['second', 'third', 'fourth']) {
      await send(tester, text);
    }
    await wait(tester, 200);
    expect(host.prompts, ['first']);
    expect(find.byTooltip('Edit Queued Message'), findsNWidgets(3));
    await tester.tap(find.text('Queued'));
    await tester.pump();
    expect(find.text('3 queued'), findsOneWidget);
    expect(find.byTooltip('Edit Queued Message'), findsNothing);
    await tester.tap(find.text('3 queued'));
    await tester.pump();
    // One can be taken back, another dropped.
    await tester.tap(find.byTooltip('Edit Queued Message').last);
    await tester.pump();
    expect(draft(tester), 'fourth');
    await tester.enterText(input, '');
    await tester.pump();
    host
      ..say('done')
      ..end();
    await wait(tester);
    expect(host.prompts, ['first', 'second']);
    await tester.tap(find.byTooltip('Cancel turn'));
    await wait(tester);
    expect(host.prompts, ['first', 'second']);
    expect(find.textContaining('are paused'), findsOneWidget);
    await tester.tap(find.text('Resume'));
    await wait(tester);
    expect(host.prompts, ['first', 'second', 'third']);
    expect(find.text('Queued'), findsNothing);
    await close(tester);
  });

  testWidgets('a message that never left returns to the composer', (
    tester,
  ) async {
    final host = Host()
      ..phase = 'stopped'
      ..failStart = true;
    await tester.pumpWidget(chat(host));
    await wait(tester);
    await send(tester, 'keep me');
    await wait(tester);
    expect(host.prompts, isEmpty);
    expect(draft(tester), 'keep me');
    expect(find.text('Sending…'), findsNothing);
    host
      ..failStart = false
      ..refusePrompt = true;
    await wait(tester, 2500);
    await tester.tap(find.byTooltip('Send'));
    await wait(tester);
    expect(draft(tester), 'keep me');
    expect(find.textContaining('outcome is unknown'), findsWidgets);
    expect(host.prompts, isEmpty);
    await close(tester);
  });

  testWidgets('Up recalls earlier messages only from an empty composer', (
    tester,
  ) async {
    final host = Host()
      ..events.addAll([
        {'kind': 'userPrompt', 'text': 'one'},
        {'kind': 'userPrompt', 'text': 'two'},
        {'kind': 'userPrompt', 'text': 'two'},
      ]);
    await tester.pumpWidget(chat(host));
    await wait(tester);
    await tester.tap(input);
    await tester.pump();
    Future<void> press(LogicalKeyboardKey key) async {
      await tester.sendKeyEvent(key);
      await tester.pump();
    }

    await press(LogicalKeyboardKey.arrowUp);
    expect(draft(tester), 'two');
    await press(LogicalKeyboardKey.arrowUp);
    expect(draft(tester), 'one');
    await press(LogicalKeyboardKey.arrowDown);
    await press(LogicalKeyboardKey.arrowDown);
    expect(draft(tester), isEmpty);
    await tester.enterText(input, 'typing');
    await tester.pump();
    await press(LogicalKeyboardKey.arrowUp);
    expect(draft(tester), 'typing');

    // From the very start of a draft, which comes back afterwards.
    tester.widget<TextField>(input).controller!.selection =
        const TextSelection.collapsed(offset: 0);
    await press(LogicalKeyboardKey.arrowUp);
    expect(draft(tester), 'two');
    await press(LogicalKeyboardKey.arrowDown);
    expect(draft(tester), 'typing');
    await press(LogicalKeyboardKey.arrowDown);
    expect(draft(tester), 'typing');
    // An edited text is a new draft.
    await tester.enterText(input, '');
    await press(LogicalKeyboardKey.arrowUp);
    await tester.enterText(input, 'two and more');
    await tester.pump();
    await press(LogicalKeyboardKey.arrowUp);
    expect(draft(tester), 'two and more');
    await close(tester);
  });

  testWidgets('Send on a phone takes the word being typed and hides the '
      'keyboard', (tester) async {
    final host = Host();
    await tester.pumpWidget(chat(host, phone: true, width: 400));
    await wait(tester);
    await tester.showKeyboard(input);
    // An Android keyboard leaves the last word open for correction.
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: 'Check it',
        selection: TextSelection.collapsed(offset: 8),
        composing: TextRange(start: 6, end: 8),
      ),
    );
    await tester.pump();
    await tester.tap(find.byTooltip('Send'));
    await tester.pump();
    expect(draft(tester), isEmpty);
    expect(find.text('Check it'), findsOneWidget);
    expect(tester.testTextInput.isVisible, isFalse);
    await wait(tester);
    await close(tester);
  });

  testWidgets(
    'a browser on a computer has the rights of a phone but a keyboard',
    (tester) async {
      final host = Host();
      await tester.pumpWidget(chat(host, phone: true, touch: false));
      await wait(tester);
      await tester.enterText(input, 'Check it');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();
      expect(draft(tester), isEmpty);
      expect(find.text('Check it'), findsOneWidget);
      await wait(tester);
      await close(tester);
    },
  );

  testWidgets('a phone shows the same chat within its width', (tester) async {
    final host = Host();
    await tester.pumpWidget(chat(host, phone: true, width: 340));
    await wait(tester);
    await send(tester, 'long ' * 400);
    await wait(tester);
    expect(find.text('Show Full Message'), findsOneWidget);
    await send(tester, 'next');
    await tester.pump();
    expect(find.text('Queued'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await close(tester);
  });
}
