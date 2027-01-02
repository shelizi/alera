import 'package:alera/src/features/ai_assist/application/ai_assist_registry.dart';
import 'package:alera/src/features/ai_assist/domain/ai_assist_settings.dart';
import 'package:alera/src/features/editor_assist/application/editor_assist_runner.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_editor_context_source.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera_management/alera_management.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('taken back text goes to the group chat again in full', () {
    final source = DesktopEditorContextSource(
      state: () => const WorkbenchState(),
      editors: EditorSessionRegistry(),
      openContext: (_) async {},
    );
    const context = ManagementEditorContext(
      tabId: 'tab',
      path: 'a.dart',
      content: 'unsaved text',
      contentState: 'full',
      unsaved: true,
    );
    String? sent() => managementSplitEditorContext(
      source.composeWith('words', context, null, conversation: 'room:bot'),
    ).context?.contentState;

    expect(sent(), 'full');
    expect(sent(), 'unchanged');
    source.forget('room');
    expect(sent(), 'full');
  });

  testWidgets('a missing management agent restores the submitted draft', (
    tester,
  ) async {
    final runner = EditorAssistRunner(
      client: ManagementAgentClient((method, _, _) async {
        return switch (method.split('.').last) {
          'sessions' => {'items': <Object?>[]},
          'preferences' => <String, Object?>{},
          _ => throw TestFailure('Unexpected request $method'),
        };
      }),
      workspaceId: 'workspace',
      abandoned: () => false,
    );
    addTearDown(runner.dispose);
    var restored = false;
    runner.ask(
      EditorAssistRequest(
        tabId: 'tab',
        words: 'words',
        choice: (provider: null, model: null, thinking: null, once: false),
        compose: (_) => throw TestFailure('No Agent can receive the draft'),
        forget: (_) {},
        editId: () => null,
        restoreDraft: () => restored = true,
      ),
    );
    await tester.pump();
    expect(restored, isTrue);
    expect(runner.error, 'Choose a management Agent.');
  });

  test('a turn that cannot be stopped does not hold up what waits', () async {
    var phase = 'ready';
    var turns = 0;
    final runner = EditorAssistRunner(
      client: ManagementAgentClient((method, payload, _) async {
        switch (method.split('.').last) {
          case 'sessions' || 'providers':
            return {'items': <Object?>[]};
          case 'preferences':
            return {'defaultProvider': 'codex'};
          case 'sessionStatus':
            return {
              'live': {'phase': phase, 'generation': 'g'},
            };
          case 'prompt':
            phase = 'running';
            return {'turnId': 't${++turns}'};
          case 'cancel':
            phase = 'ready';
            throw StateError('gone');
          default:
            return <String, Object?>{};
        }
      }),
      workspaceId: 'workspace',
      abandoned: () => false,
    );
    final composed = <String>[];
    for (final words in ['one', 'two']) {
      runner.ask(
        EditorAssistRequest(
          tabId: 'tab',
          words: words,
          choice: (provider: null, model: null, thinking: null, once: false),
          compose: (_) {
            composed.add(words);
            return words;
          },
          forget: (_) {},
          editId: () => null,
        ),
      );
    }
    await Future<void>.delayed(const Duration(milliseconds: 100));
    await runner.cancelCurrent();
    await Future<void>.delayed(const Duration(milliseconds: 100));
    expect(composed, ['one', 'two']);
    await runner.cancelAll();
  });

  test('the answer is read once the Host has saved all of it', () async {
    final host = _Host(savedPerPoll: 100);
    final runner = host.ask();
    while (runner.busy) {
      await Future<void>.delayed(const Duration(milliseconds: 100));
    }
    expect(runner.error, isNull);
    // More than one page of history, all of it.
    expect(runner.reply, List.generate(300, (n) => '$n;').join());
  });

  // What the box really sends carries the editor, which the history sets
  // apart from the words of the message.
  test('the answer to a request with an editor context is shown', () async {
    final sent = managementWithEditorContext(
      'words',
      ManagementEditorContext(
        tabId: 'tab',
        path: 'a.dart',
        ask: managementEditAsk('1a2b3c4d'),
      ),
      maxBytes: 65536,
    );
    expect(ManagementMessage.fromUser(sent).text, isNot(contains('1a2b3c4d')));
    final host = _Host(savedPerPoll: 1000);
    final runner = host.ask(sent: sent);
    while (runner.busy) {
      await Future<void>.delayed(const Duration(milliseconds: 100));
    }
    expect(runner.error, isNull);
    expect(runner.reply, List.generate(300, (n) => '$n;').join());
  });

  test('nothing is asked of an Agent that cannot be limited', () async {
    final asked = <String>[];
    final runner = EditorAssistRunner(
      client: ManagementAgentClient((method, _, _) async {
        final name = method.split('.').last;
        asked.add(name);
        return switch (name) {
          'sessions' => {'items': <Object?>[]},
          'preferences' => {'defaultProvider': 'codex'},
          'sessionStatus' => {
            'live': {'phase': 'ready', 'generation': 'g'},
          },
          'editorAssistant' => throw StateError('Only Claude Code.'),
          _ => <String, Object?>{},
        };
      }),
      workspaceId: 'workspace',
      abandoned: () => false,
    );
    addTearDown(runner.dispose);
    runner.ask(
      EditorAssistRequest(
        tabId: 'tab',
        words: 'words',
        choice: (provider: null, model: null, thinking: null, once: false),
        compose: (_) => 'words',
        forget: (_) {},
        editId: () => null,
      ),
    );
    while (runner.busy) {
      await Future<void>.delayed(const Duration(milliseconds: 100));
    }
    expect(runner.error, 'Only Claude Code.');
    expect(asked, isNot(contains('prompt')));
  });

  // No request of this path asks for a quota, so a Devin without any left is
  // still asked for its free model.
  test('Devin is asked with the whole file and without any quota', () async {
    final asked = <String>[];
    String? sent;
    var model = 'unset';
    final runner = EditorAssistRunner(
      client: ManagementAgentClient((method, payload, _) async {
        final name = method.split('.').last;
        asked.add(name);
        switch (name) {
          case 'sessions':
            return {'items': <Object?>[]};
          case 'providers':
            return {
              'items': [
                {'provider': 'devin', 'available': true},
              ],
            };
          case 'editorAssistant':
            model = '${payload['model']}';
            return {'model': 'swe-2-flash-medium', 'models': <Object?>[]};
          case 'sessionStatus':
            return {
              'live': {
                'phase': 'ready',
                'generation': 'g',
                'editorProblem': 'Not a change.',
              },
            };
          case 'prompt':
            sent = payload['text'] as String?;
            return {'turnId': 't'};
          case 'sessionHistory':
            return {
              'managementSessionId': payload['managementSessionId'],
              'items': <Object?>[],
              'nextBeforeSequence': null,
              'latestSequence': null,
              'hasOlder': false,
            };
          default:
            return <String, Object?>{};
        }
      }),
      workspaceId: 'workspace',
      abandoned: () => false,
    );
    addTearDown(runner.dispose);
    runner.ask(
      EditorAssistRequest(
        tabId: 'tab',
        words: 'words',
        choice: (provider: 'devin', model: null, thinking: null, once: false),
        compose: (_) => 'part',
        composeWhole: (_) => 'whole',
        forget: (_) {},
        editId: () => null,
      ),
    );
    while (runner.busy) {
      await Future<void>.delayed(const Duration(milliseconds: 100));
    }
    expect(sent, 'whole');
    expect(model, 'null');
    expect(runner.model, 'swe-2-flash-medium');
    expect(runner.error, 'Not a change.');
    expect(asked.where((name) => name.contains('quota')), isEmpty);
  });

  test('the editor assistant asks Devin for its free model by default', () {
    const settings = AiAssistSettings(
      agent: 'devin',
      selectedModelByAgent: {'devin': 'swe-2-max'},
    );
    expect(
      settings.modelForOperation(AiAssistOperation.editorAssist),
      devinEditorAssistModel,
    );
    expect(
      settings.modelForOperation(AiAssistOperation.agentTitle),
      'swe-2-max',
    );
    final models = parseDevinModels(
      '  swe-2-flash-medium  SWE-2 Flash Medium  [262K context, Free]\n'
      '  adaptive  Adaptive  [200K context, \$1 / 1M Input]\n',
    );
    expect(models.map((model) => model.label), [
      'SWE-2 Flash Medium (Free)',
      'Adaptive',
    ]);
  });

  testWidgets('a turn that is never saved is told, not shown in part', (
    tester,
  ) async {
    final runner = _Host(savedPerPoll: 0).ask();
    await tester.pump(const Duration(seconds: 30));
    for (var n = 0; n < 60; n++) {
      await tester.pump(const Duration(milliseconds: 400));
    }
    expect(runner.error, 'Some live history has not been saved.');
    expect(runner.reply, isNull);
  });
}

/// A conversation as the Host keeps it: it saves a turn after it ended, and
/// refuses to be asked to while the conversation lives.
class _Host {
  _Host({required this.savedPerPoll});

  final int savedPerPoll;
  final events = <Map<String, Object?>>[];
  var saved = 0;
  var phase = 'ready';

  EditorAssistRunner ask({String sent = 'words'}) =>
      EditorAssistRunner(
        client: ManagementAgentClient(_call),
        workspaceId: 'workspace',
        abandoned: () => false,
      )..ask(
        EditorAssistRequest(
          tabId: 'tab',
          words: 'words',
          choice: (provider: null, model: null, thinking: null, once: false),
          compose: (_) => sent,
          forget: (_) {},
          editId: () => null,
        ),
      );

  Future<Map<String, Object?>> _call(
    String method,
    Map<String, Object?> payload,
    Object? _,
  ) async {
    final id = payload['managementSessionId'];
    switch (method.split('.').last) {
      case 'sessions' || 'providers':
        return {'items': <Object?>[]};
      case 'preferences':
        return {'defaultProvider': 'codex'};
      case 'flushHistory':
        throw StateError('The active session checkpoints automatically.');
      case 'sessionStatus':
        if (phase == 'running') {
          phase = 'ready';
        } else {
          saved = (saved + savedPerPoll).clamp(0, events.length);
        }
        return {
          'live': {
            'phase': phase,
            'generation': 'g',
            'latestCursor': events.length,
            'historySavedThroughCursor': saved,
          },
        };
      case 'prompt':
        events.add({'kind': 'userPrompt', 'text': payload['text']});
        for (var n = 0; n < 300; n++) {
          events.add({
            'kind': 'update',
            'update': {
              'sessionUpdate': 'agent_message_chunk',
              'content': {'type': 'text', 'text': '$n;'},
            },
          });
        }
        events.add({'kind': 'promptFinished', 'turnId': 't'});
        phase = 'running';
        return {'turnId': 't'};
      case 'sessionHistory':
        final end = ((payload['beforeSequence'] as int?) ?? saved + 1) - 1;
        final start = (end - (payload['limit'] as int)).clamp(0, end);
        return {
          'managementSessionId': id,
          'items': [
            for (var n = start; n < end; n++)
              {
                'sequence': n + 1,
                'cursor': n + 1,
                'generation': 'g',
                'event': events[n],
              },
          ],
          'nextBeforeSequence': end > start ? start + 1 : null,
          'latestSequence': end > start ? end : null,
          'hasOlder': start > 0,
        };
      default:
        return <String, Object?>{};
    }
  }
}
