import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart'
    show Host, chat, close, draft, generation, id, input, send, wait;

ManagementJson update(ManagementJson value) => {
  'kind': 'update',
  'update': value,
};

void main() {
  Iterable<ManagementJson> asked(Host host, String method) =>
      host.requests.where((r) => r.$1 == method).map((r) => r.$2);

  testWidgets('thoughts and tool details open in place', (tester) async {
    final host = Host();
    host.events.addAll([
      {'kind': 'userPrompt', 'text': 'go'},
      for (final part in ['Let me ', 'look.'])
        update({
          'sessionUpdate': 'agent_thought_chunk',
          'content': {'type': 'text', 'text': part},
        }),
      update({
        'sessionUpdate': 'tool_call',
        'toolCallId': 'edit-1',
        'title': 'Edit a.dart',
        'status': 'completed',
        'kind': 'edit',
        'files': [
          {'path': 'src/a.dart', 'added': 2, 'removed': 1},
        ],
      }),
    ]);
    await tester.pumpWidget(chat(host));
    await wait(tester);
    expect(find.textContaining('Let me'), findsNothing);
    await tester.tap(find.text('Thought'));
    await tester.pump();
    expect(find.text('Let me look.'), findsOneWidget);
    expect(find.textContaining('+2'), findsOneWidget);
    expect(asked(host, 'toolDetail'), isEmpty);
    await tester.tap(find.text('Edit a.dart'));
    await wait(tester, 200);
    expect(asked(host, 'toolDetail').single, {
      'managementSessionId': id,
      'generation': generation,
      'toolCallId': 'edit-1',
    });
    expect(find.text('the input'), findsOneWidget);
    expect(find.text('the output'), findsOneWidget);
    expect(find.text('a.dart'), findsOneWidget);
    expect(find.textContaining('+more'), findsOneWidget);
    await close(tester);
  });

  testWidgets('tasks and context follow the Agent', (tester) async {
    final host = Host();
    host.live.addAll({
      'plan': [
        {'content': 'Read', 'status': 'completed'},
        {'content': 'Write', 'status': 'in_progress'},
      ],
      'usage': {'used': 50000, 'size': 200000},
    });
    await tester.pumpWidget(chat(host));
    await wait(tester);
    expect(find.text('Tasks 1/2'), findsOneWidget);
    expect(find.text('Write'), findsOneWidget);
    expect(find.text('Read'), findsNothing);
    await tester.tap(find.text('Tasks 1/2'));
    await tester.pump();
    expect(find.text('Read'), findsOneWidget);
    expect(
      find.byTooltip('Context 25% used, 50k of 200k tokens'),
      findsOneWidget,
    );
    host.live['plan'] = [
      {'content': 'Read', 'status': 'completed'},
    ];
    await wait(tester);
    expect(find.textContaining('Tasks'), findsNothing);
    await close(tester);
  });

  testWidgets('commands and files are completed from the keyboard', (
    tester,
  ) async {
    final host = Host();
    host.live['commands'] = [
      {'name': 'review', 'description': 'Review changes', 'hint': 'branch'},
      {'name': 'compact', 'description': 'Shorten', 'hint': ''},
    ];
    await tester.pumpWidget(
      chat(
        host,
        platform: ManagementChatPlatform(
          findFiles: (_, query) async => [
            (insert: r'C:\w\main.dart', title: 'main.dart', detail: query),
          ],
        ),
      ),
    );
    await wait(tester);
    await tester.tap(input);
    // Typed as an edit, because a raw key event ends test composition.
    void type(String text) =>
        tester.widget<TextField>(input).controller!.value = TextEditingValue(
          text: text,
          selection: TextSelection.collapsed(offset: text.length),
        );
    type('/');
    await tester.pump();
    expect(find.text('/review branch'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expect(draft(tester), '/compact ');
    expect(host.prompts, isEmpty);
    expect(find.text('/review branch'), findsNothing);
    type('/compact');
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await wait(tester);
    expect(host.prompts, ['/compact']);
    type('see @ma');
    await wait(tester, 200);
    expect(find.text('main.dart'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();
    expect(draft(tester), r'see C:\w\main.dart ');
    type('see @ma');
    await wait(tester, 200);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await wait(tester, 200);
    expect(find.text('main.dart'), findsNothing);
    await close(tester);
  });

  testWidgets('files are attached, uploaded and sent without text', (
    tester,
  ) async {
    final host = Host();
    await tester.pumpWidget(
      chat(
        host,
        phone: true,
        platform: ManagementChatPlatform(
          pickFiles: () async => [
            ManagementAttachment.upload('big.txt', Uint8List(300 * 1024)),
            ManagementAttachment.upload('small.txt', Uint8List(3)),
          ],
        ),
      ),
    );
    await wait(tester);
    await tester.tap(find.byTooltip('Attach Files'));
    await tester.pump();
    expect(find.text('big.txt'), findsOneWidget);
    await tester.tap(find.byTooltip('Remove Attachment').last);
    await tester.pump();
    expect(find.text('small.txt'), findsNothing);
    await tester.tap(find.byTooltip('Send'));
    await wait(tester);
    final parts = asked(host, 'uploadAttachment').toList();
    expect(parts.map((p) => p['offset']), [0, 256 * 1024]);
    expect(asked(host, 'prompt').single['attachments'], [
      {'id': parts.first['uploadId']},
    ]);
    expect(find.byTooltip('Remove Attachment'), findsNothing);
    expect(find.text('sent'), findsOneWidget);
    await close(tester);
  });

  testWidgets('pasting attaches files and leaves text alone', (tester) async {
    final host = Host();
    var files = [ManagementAttachment.file(r'C:\pics\shot.txt')];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async => call.method == 'Clipboard.getData'
          ? {'text': 'plain'}
          : call.method == 'Clipboard.hasStrings'
          ? {'value': true}
          : null,
    );
    await tester.pumpWidget(
      chat(
        host,
        platform: ManagementChatPlatform(pastedFiles: () async => files),
      ),
    );
    await wait(tester);
    await tester.tap(input);
    await tester.pump();
    Future<void> paste() async {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await wait(tester, 100);
    }

    await paste();
    expect(find.text('shot.txt'), findsOneWidget);
    expect(draft(tester), isEmpty);
    files = [];
    await paste();
    expect(draft(tester), 'plain');
    await close(tester);
  }, variant: TargetPlatformVariant.only(TargetPlatform.windows));

  testWidgets('a queued message can go first by stopping the turn', (
    tester,
  ) async {
    final host = Host();
    await tester.pumpWidget(chat(host));
    await wait(tester);
    await send(tester, 'first');
    await wait(tester);
    await send(tester, 'second');
    await send(tester, 'third');
    await tester.tap(
      find.byTooltip('Send Now, Stopping the Current Turn').last,
    );
    await wait(tester);
    expect(asked(host, 'cancel'), hasLength(1));
    expect(host.prompts, ['first', 'third']);
    expect(find.text('1 queued, sent when this turn ends'), findsOneWidget);
    await close(tester);
  });

  testWidgets('editing goes back only when it is sent', (tester) async {
    final host = Host();
    host.events.addAll([
      {'kind': 'userPrompt', 'text': 'one'},
      {'kind': 'userPrompt', 'text': 'two'},
    ]);
    await tester.pumpWidget(chat(host));
    await wait(tester);
    await tester.enterText(input, 'unsent');
    await tester.tap(find.byTooltip('Edit and Send Again').last);
    await tester.pump();
    expect(draft(tester), 'two');
    await tester.tap(find.text('Cancel Edit'));
    await tester.pump();
    expect(draft(tester), 'unsent');
    expect(asked(host, 'rewindSession'), isEmpty);
    await tester.tap(find.byTooltip('Edit and Send Again').last);
    await tester.pump();
    await tester.enterText(input, 'two, better');
    await tester.pump();
    await tester.tap(find.byTooltip('Send'));
    await wait(tester, 1500);
    expect(asked(host, 'rewindSession').single, {
      'managementSessionId': id,
      'expectedRevision': 1,
      'generation': generation,
      'cursor': 2,
    });
    expect(host.prompts, ['two, better']);
    expect(find.text('two'), findsNothing);
    expect(find.text('two, better'), findsOneWidget);
    expect(find.text('Cancel Edit'), findsNothing);
    expect(draft(tester), 'unsent');
    await close(tester);
  });

  testWidgets('choosing an Agent keeps the chat and its messages', (
    tester,
  ) async {
    final host = Host();
    host.events.add({'kind': 'userPrompt', 'text': 'one'});
    await tester.pumpWidget(chat(host));
    await wait(tester);
    await tester.tap(find.byKey(const ValueKey('management-quick-agent')));
    await wait(tester);
    await tester.tap(find.text('Devin').last);
    await wait(tester, 1500);
    expect(asked(host, 'switchAgent').single, {
      'managementSessionId': id,
      'expectedRevision': 1,
      'provider': 'devin',
    });
    expect(asked(host, 'createSession'), isEmpty);
    expect(find.text('Agent: Devin'), findsOneWidget);
    expect(find.text('one'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a fork opens with the message it left out', (tester) async {
    final host = Host();
    host.events.addAll([
      {'kind': 'userPrompt', 'text': 'one'},
      {'kind': 'userPrompt', 'text': 'two'},
    ]);
    final opened = <(String, String)>[];
    await tester.pumpWidget(
      chat(
        host,
        platform: ManagementChatPlatform(
          openChat: (chat, title) => opened.add((chat, title)),
        ),
      ),
    );
    await wait(tester);
    await tester.tap(find.byTooltip('Fork before Here').last);
    await wait(tester);
    final request = asked(host, 'forkBotSession').single;
    expect(request['cursor'], 2);
    expect(opened.single, (request['managementSessionId'], 'Chat (Fork)'));
    expect(host.memory.draft(opened.single.$1), 'two');
    await close(tester);
  });

  testWidgets('find and the rail reach messages far away', (tester) async {
    final host = Host();
    for (var i = 0; i < 120; i++) {
      host.events.addAll([
        {'kind': 'userPrompt', 'text': 'question $i'},
        update({
          'sessionUpdate': 'agent_message_chunk',
          'content': {
            'type': 'text',
            'text': i == 7 ? 'the needle' : 'answer $i\n\n' * (i % 5 + 1),
          },
        }),
        {'kind': 'promptFinished', 'stopReason': 'end_turn', 'elapsedMs': 1},
      ]);
    }
    await tester.pumpWidget(chat(host));
    await wait(tester, 1500);
    expect(find.text('question 119'), findsOneWidget);
    await tester.tap(input);
    await tester.pump();
    // A click beside the composer takes the focus from it, not from the chat.
    await tester.tapAt(tester.getCenter(find.text('question 119')));
    await tester.pump();
    await tester.pump();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pump();
    final field = find.byKey(const ValueKey('management-find-input'));
    await tester.enterText(field, 'needle');
    await wait(tester, 1500);
    expect(find.text('1/1'), findsOneWidget);
    expect(find.text('the needle').hitTestable(), findsOneWidget);
    await tester.enterText(field, 'question 11');
    await wait(tester, 1500);
    expect(find.text('11/11'), findsOneWidget);
    expect(find.text('question 119').hitTestable(), findsOneWidget);
    await tester.tap(find.byTooltip('Previous Match'));
    await wait(tester, 1500);
    expect(find.text('question 118').hitTestable(), findsOneWidget);
    await tester.tap(find.byTooltip('Close').last);
    await tester.pump();
    expect(field, findsNothing);
    await close(tester);
  });
}
