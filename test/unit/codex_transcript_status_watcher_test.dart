import 'dart:convert';
import 'dart:io';

import 'package:alera/src/features/agent_status/application/agent_status_controller.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/agent_status/infra/codex_transcript_status_watcher.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  group('CodexTranscriptStatusWatcher', () {
    late Directory tempDir;
    late File transcript;
    late _FakeStatusSink sink;
    late CodexTranscriptStatusWatcher watcher;

    setUp(() async {
      tempDir = await Directory.systemTemp.createTemp(
        'alera-codex-transcript-',
      );
      transcript = File('${tempDir.path}/rollout.jsonl');
      sink = _FakeStatusSink();
      watcher = CodexTranscriptStatusWatcher(sink, const Duration(minutes: 1));
    });

    tearDown(() {
      watcher.dispose();
      if (tempDir.existsSync()) {
        tempDir.deleteSync(recursive: true);
      }
    });

    test('emits waiting event for request_user_input function call', () async {
      transcript.writeAsStringSync(
        '${jsonEncode(<String, Object?>{
          'type': 'event_msg',
          'payload': <String, Object?>{'type': 'task_started', 'turn_id': 'turn-1'},
        })}\n',
      );
      watcher.observeHookEvent(
        _event(
          hookEventName: 'UserPromptSubmit',
          payload: <String, Object?>{
            'turn_id': 'turn-1',
            'transcript_path': transcript.path,
            'prompt': 'ask me',
          },
        ),
      );
      await watcher.scanNowForTesting('session-1');

      transcript.writeAsStringSync(
        '${jsonEncode(<String, Object?>{
          'type': 'response_item',
          'payload': <String, Object?>{
            'type': 'function_call',
            'name': 'request_user_input',
            'call_id': 'call-1',
            'arguments': jsonEncode(<String, Object?>{
              'questions': <Object?>[
                <String, Object?>{'question': 'Which option?'},
              ],
            }),
          },
        })}\n',
        mode: .append,
      );
      await watcher.scanNowForTesting('session-1');

      expect(sink.events, hasLength(1));
      final event = sink.events.single;
      expect(event.agentType, AgentType.codex);
      expect(event.hookEventName, 'PreToolUse');
      expect(event.version, 'codex-transcript');
      expect(event.payload['tool_name'], 'request_user_input');
      expect(event.payload['tool_use_id'], 'call-1');
      expect(event.payload['tool_input'], <String, Object?>{
        'questions': <Object?>[
          <String, Object?>{'question': 'Which option?'},
        ],
      });
    });

    test('marks request tool as working again after output', () async {
      transcript.writeAsStringSync('');
      watcher.observeHookEvent(
        _event(
          hookEventName: 'UserPromptSubmit',
          payload: <String, Object?>{
            'turn_id': 'turn-1',
            'transcript_path': transcript.path,
            'prompt': 'ask permission',
          },
        ),
      );
      await watcher.scanNowForTesting('session-1');

      transcript.writeAsStringSync(
        '${jsonEncode(<String, Object?>{
          'type': 'response_item',
          'payload': <String, Object?>{
            'type': 'function_call',
            'name': 'request_permissions',
            'call_id': 'call-1',
            'arguments': jsonEncode(<String, Object?>{'reason': 'Need write access.'}),
          },
        })}\n'
        '${jsonEncode(<String, Object?>{
          'type': 'response_item',
          'payload': <String, Object?>{'type': 'function_call_output', 'call_id': 'call-1', 'output': '{}'},
        })}\n',
        mode: .append,
      );
      await watcher.scanNowForTesting('session-1');

      expect(sink.events.map((event) => event.hookEventName), <String>[
        'PreToolUse',
        'PostToolUse',
      ]);
      expect(sink.events.first.payload['tool_name'], 'request_permissions');
      expect(sink.events.last.payload['tool_name'], 'request_permissions');
    });

    test('reads hook names from payloads and handles event message waits', () async {
      transcript.writeAsStringSync('');
      watcher.observeHookEvent(
        _event(
          hookEventName: null,
          payload: <String, Object?>{
            'hook_event_name': 'UserPromptSubmit',
            'turn_id': 'turn-1',
            'transcript_path': transcript.path,
          },
        ),
      );
      await watcher.scanNowForTesting('session-1');

      transcript.writeAsStringSync(
        '${jsonEncode(<String, Object?>{
          'type': 'turn_context',
          'payload': <String, Object?>{'turn_id': 'turn-1'},
        })}\n'
        '${jsonEncode(<String, Object?>{
          'type': 'event_msg',
          'payload': <String, Object?>{
            'type': 'request_user_input',
            'call_id': 'input-1',
            'questions': <Object?>[
              <String, Object?>{'question': 'Continue?'},
            ],
          },
        })}\n'
        '${jsonEncode(<String, Object?>{
          'type': 'event_msg',
          'payload': <String, Object?>{'type': 'request_permissions', 'call_id': 'permission-1', 'reason': 'Need access'},
        })}\n',
        mode: .append,
      );
      await watcher.scanNowForTesting('session-1');

      expect(sink.events.map((event) => event.payload['tool_name']), <String>[
        'request_user_input',
        'request_permissions',
      ]);
      expect(sink.events.first.payload['tool_input'], <String, Object?>{
        'questions': <Object?>[
          <String, Object?>{'question': 'Continue?'},
        ],
      });
      expect(
        sink.events.last.payload['tool_input'],
        containsPair('reason', 'Need access'),
      );
    });

    test('deduplicates request aliases and clears watches on stop', () async {
      transcript.writeAsStringSync('');
      watcher.observeHookEvent(
        _event(
          hookEventName: 'UserPromptSubmit',
          payload: <String, Object?>{'transcript_path': transcript.path},
        ),
      );
      await watcher.scanNowForTesting('session-1');

      final call = jsonEncode(<String, Object?>{
        'type': 'response_item',
        'payload': <String, Object?>{
          'type': 'function_call',
          'name': 'functions.request_approval',
          'arguments': 'raw approval',
        },
      });
      transcript.writeAsStringSync('$call\n$call\n', mode: .append);
      await watcher.scanNowForTesting('session-1');
      watcher.observeHookEvent(
        _event(hookEventName: 'Stop', payload: const <String, Object?>{}),
      );
      transcript.writeAsStringSync('$call\n', mode: .append);
      await watcher.scanNowForTesting('session-1');

      expect(sink.events, hasLength(1));
      expect(
        sink.events.single.payload['tool_name'],
        'functions.request_approval',
      );
      expect(sink.events.single.payload['tool_input'], 'raw approval');
    });

    test(
      'duplicate explicit turn retains partial lines and pending tools',
      () async {
        String record(String type, Map<String, Object?> payload) =>
            '${jsonEncode({'type': type, 'payload': payload})}\n';
        final prompt = _event(
          hookEventName: 'UserPromptSubmit',
          payload: {'turn_id': 'turn-1', 'transcript_path': transcript.path},
        );
        transcript.writeAsStringSync(
          record('event_msg', {'type': 'task_started', 'turn_id': 'turn-1'}),
        );
        watcher.observeHookEvent(prompt);
        await watcher.scanNowForTesting('session-1');
        final call = record('response_item', {
          'type': 'function_call',
          'name': 'request_permissions',
          'call_id': 'call-1',
          'arguments': jsonEncode({'reason': 'Need access'}),
        });
        final output = record('response_item', {
          'type': 'function_call_output',
          'call_id': 'call-1',
          'output': 'done',
        });
        final split = output.length ~/ 2;
        transcript.writeAsStringSync(
          call + output.substring(0, split),
          mode: .append,
        );
        await watcher.scanNowForTesting('session-1');
        expect(sink.events.map((e) => e.hookEventName), ['PreToolUse']);

        for (var i = 0; i < 20; i++) {
          watcher.observeHookEvent(prompt);
        }
        await watcher.scanNowForTesting('session-1');
        expect(sink.events.map((e) => e.hookEventName), ['PreToolUse']);

        transcript.writeAsStringSync(
          output.substring(split) +
              call +
              output +
              record('event_msg', {
                'type': 'task_complete',
                'turn_id': 'turn-1',
                'last_agent_message': 'done',
              }),
          mode: .append,
        );
        await watcher.scanNowForTesting('session-1');
        expect(sink.events.map((e) => e.hookEventName), [
          'PreToolUse',
          'PostToolUse',
          'Stop',
        ]);
        expect(sink.events[1].payload['tool_use_id'], 'call-1');
        expect(sink.events.last.payload['last_assistant_message'], 'done');
      },
    );

    for (final changed in ['turn', 'workspace', 'tab', 'path', 'unknown']) {
      test('new watch when $changed identity differs or is unknown', () async {
        String record(String type, Map<String, Object?> payload) =>
            '${jsonEncode({'type': type, 'payload': payload})}\n';
        final nextTranscript = changed == 'path'
            ? File('${tempDir.path}/next-rollout.jsonl')
            : transcript;
        AgentHookEvent prompt({required bool next}) => AgentHookEvent(
          terminalSessionId: 'session-1',
          workspaceId: next && changed == 'workspace'
              ? 'workspace-2'
              : 'workspace-1',
          tabId: next && changed == 'tab' ? 'tab-2' : 'tab-1',
          agentType: .codex,
          hookEventName: 'UserPromptSubmit',
          payload: {
            'transcript_path': next ? nextTranscript.path : transcript.path,
            if (changed != 'unknown')
              'turn_id': next && changed == 'turn' ? 'turn-2' : 'turn-1',
          },
        );
        final call = record('response_item', {
          'type': 'function_call',
          'name': 'request_permissions',
          'call_id': 'same-call',
          'arguments': '{}',
        });
        transcript.writeAsStringSync('');
        watcher.observeHookEvent(prompt(next: false));
        await watcher.scanNowForTesting('session-1');
        transcript.writeAsStringSync(call, mode: .append);
        await watcher.scanNowForTesting('session-1');
        expect(sink.events, hasLength(1));

        nextTranscript.writeAsStringSync('');
        watcher.observeHookEvent(prompt(next: true));
        await watcher.scanNowForTesting('session-1');
        nextTranscript.writeAsStringSync(call, mode: .append);
        await watcher.scanNowForTesting('session-1');
        expect(sink.events, hasLength(2));
        expect(sink.events.last.hookEventName, 'PreToolUse');
        expect(sink.events.last.workspaceId, prompt(next: true).workspaceId);
        expect(sink.events.last.tabId, prompt(next: true).tabId);
        expect(
          sink.events.last.payload['transcript_path'],
          nextTranscript.path,
        );
      });
    }

    test('a disposed watch is never reused for an explicit turn', () async {
      String record(String type, Map<String, Object?> payload) =>
          '${jsonEncode({'type': type, 'payload': payload})}\n';
      final prompt = _event(
        hookEventName: 'UserPromptSubmit',
        payload: {'turn_id': 'turn-1', 'transcript_path': transcript.path},
      );
      transcript.writeAsStringSync('');
      watcher.observeHookEvent(prompt);
      await watcher.scanNowForTesting('session-1');
      transcript.writeAsStringSync(
        record('event_msg', {'type': 'task_complete', 'turn_id': 'turn-1'}),
        mode: .append,
      );
      await watcher.scanNowForTesting('session-1');
      expect(sink.events.map((e) => e.hookEventName), ['Stop']);

      transcript.writeAsStringSync('');
      watcher.observeHookEvent(prompt);
      await watcher.scanNowForTesting('session-1');
      transcript.writeAsStringSync(
        record('event_msg', {
          'type': 'request_user_input',
          'call_id': 'new-call',
          'questions': ['Continue?'],
        }),
        mode: .append,
      );
      await watcher.scanNowForTesting('session-1');
      expect(sink.events.map((e) => e.hookEventName), ['Stop', 'PreToolUse']);
    });

    test('replaces an existing watch for the same terminal session', () async {
      final nextTranscript = File('${tempDir.path}/next-rollout.jsonl')
        ..writeAsStringSync('');
      transcript.writeAsStringSync('');
      watcher.observeHookEvent(
        _event(
          hookEventName: 'UserPromptSubmit',
          payload: <String, Object?>{'transcript_path': transcript.path},
        ),
      );
      watcher.observeHookEvent(
        _event(
          hookEventName: 'UserPromptSubmit',
          payload: <String, Object?>{'transcript_path': nextTranscript.path},
        ),
      );
      await watcher.scanNowForTesting('session-1');

      nextTranscript.writeAsStringSync(
        '${jsonEncode(<String, Object?>{
          'type': 'response_item',
          'payload': <String, Object?>{'type': 'function_call', 'name': 'request_user_input', 'call_id': 'call-1', 'arguments': '{}'},
        })}\n',
        mode: .append,
      );
      await watcher.scanNowForTesting('session-1');

      expect(sink.events, hasLength(1));
      expect(sink.events.single.payload['tool_name'], 'request_user_input');
    });

    test('ignores non-Codex and incomplete hook events', () async {
      watcher.observeHookEvent(
        AgentHookEvent(
          terminalSessionId: 'session-2',
          workspaceId: 'workspace-1',
          tabId: 'tab-1',
          agentType: .claude,
          hookEventName: 'UserPromptSubmit',
          payload: <String, Object?>{'transcript_path': transcript.path},
        ),
      );
      watcher.observeHookEvent(
        _event(
          hookEventName: 'PreToolUse',
          payload: <String, Object?>{'transcript_path': transcript.path},
        ),
      );
      watcher.observeHookEvent(
        _event(
          hookEventName: 'UserPromptSubmit',
          payload: const <String, Object?>{},
        ),
      );

      await watcher.scanNowForTesting('session-1');
      await watcher.scanNowForTesting('session-2');

      expect(sink.events, isEmpty);
    });

    test('marks interrupted turn as stopped after permission cancellation', () async {
      transcript.writeAsStringSync('');
      watcher.observeHookEvent(
        _event(
          hookEventName: 'UserPromptSubmit',
          payload: <String, Object?>{
            'turn_id': 'turn-1',
            'transcript_path': transcript.path,
            'prompt': 'write a file',
          },
        ),
      );
      await watcher.scanNowForTesting('session-1');

      transcript.writeAsStringSync(
        '${jsonEncode(<String, Object?>{
          'type': 'event_msg',
          'payload': <String, Object?>{'type': 'turn_aborted', 'turn_id': 'turn-1', 'reason': 'interrupted'},
        })}\n',
        mode: .append,
      );
      await watcher.scanNowForTesting('session-1');

      expect(sink.events, hasLength(1));
      final event = sink.events.single;
      expect(event.hookEventName, 'Stop');
      expect(event.version, 'codex-transcript');
      expect(event.payload['is_interrupt'], isTrue);
    });

    test('marks completed transcript turn as stopped with last message', () async {
      transcript.writeAsStringSync('');
      watcher.observeHookEvent(
        _event(
          hookEventName: 'UserPromptSubmit',
          payload: <String, Object?>{
            'turn_id': 'turn-1',
            'transcript_path': transcript.path,
            'prompt': 'finish',
          },
        ),
      );
      await watcher.scanNowForTesting('session-1');

      transcript.writeAsStringSync(
        '${jsonEncode(<String, Object?>{
          'type': 'event_msg',
          'payload': <String, Object?>{'type': 'task_complete', 'turn_id': 'turn-1', 'last_agent_message': 'Done.'},
        })}\n',
        mode: .append,
      );
      await watcher.scanNowForTesting('session-1');

      expect(sink.events, hasLength(1));
      final event = sink.events.single;
      expect(event.hookEventName, 'Stop');
      expect(event.payload['is_interrupt'], isFalse);
      expect(event.payload['last_assistant_message'], 'Done.');
    });

    test(
      'preserves multibyte JSONL records split across file appends',
      () async {
        transcript.writeAsStringSync('');
        watcher.observeHookEvent(
          _event(
            hookEventName: 'UserPromptSubmit',
            payload: <String, Object?>{
              'turn_id': 'turn-1',
              'transcript_path': transcript.path,
            },
          ),
        );
        await watcher.scanNowForTesting('session-1');
        const message = '已完成驗證😀';
        final line =
            jsonEncode({
              'type': 'event_msg',
              'payload': {
                'type': 'task_complete',
                'turn_id': 'turn-1',
                'last_agent_message': message,
              },
            }) +
            '\n';
        final encoded = utf8.encode(line);
        final split = encoded.indexOf(utf8.encode('已').first) + 1;
        transcript.writeAsBytesSync(encoded.sublist(0, split), mode: .append);
        await watcher.scanNowForTesting('session-1');
        expect(sink.events, isEmpty);
        transcript.writeAsBytesSync(encoded.sublist(split), mode: .append);
        await watcher.scanNowForTesting('session-1');
        expect(sink.events, hasLength(1));
        expect(sink.events.single.hookEventName, 'Stop');
        expect(sink.events.single.payload['last_assistant_message'], message);
      },
    );

    test(
      'reads large incremental batches without splitting Unicode records',
      () async {
        transcript.writeAsStringSync('');
        watcher.observeHookEvent(
          _event(
            hookEventName: 'UserPromptSubmit',
            payload: <String, Object?>{
              'turn_id': 'turn-1',
              'transcript_path': transcript.path,
            },
          ),
        );
        await watcher.scanNowForTesting('session-1');
        final message = '測試😀' * 24000;
        transcript.writeAsStringSync(
          jsonEncode({
                'type': 'event_msg',
                'payload': {
                  'type': 'task_complete',
                  'turn_id': 'turn-1',
                  'last_agent_message': message,
                },
              }) +
              '\n',
          mode: .append,
        );
        await watcher.scanNowForTesting('session-1');
        expect(sink.events, hasLength(1));
        expect(sink.events.single.payload['last_assistant_message'], message);
      },
    );

    test(
      'rewinds a truncated transcript and discards stale partial bytes',
      () async {
        transcript.writeAsStringSync('');
        watcher.observeHookEvent(
          _event(
            hookEventName: 'UserPromptSubmit',
            payload: <String, Object?>{
              'turn_id': 'turn-1',
              'transcript_path': transcript.path,
            },
          ),
        );
        await watcher.scanNowForTesting('session-1');
        transcript.writeAsStringSync(
          '{"unfinished":"${'x' * 70000}',
          mode: .append,
        );
        await watcher.scanNowForTesting('session-1');
        expect(sink.events, isEmpty);
        transcript.writeAsStringSync('');
        await watcher.scanNowForTesting('session-1');
        transcript.writeAsStringSync(
          '{"type":"event_msg","payload":{"type":"task_complete","turn_id":"turn-1","last_agent_message":"recovered"}}\n',
          mode: .append,
        );
        await watcher.scanNowForTesting('session-1');
        expect(sink.events, hasLength(1));
        expect(
          sink.events.single.payload['last_assistant_message'],
          'recovered',
        );
      },
    );

    test(
      'without a turn id, truncation does not replay an old completion',
      () async {
        transcript.writeAsStringSync(
          '{"type":"ignored","padding":"${'x' * 10000}"}\n',
        );
        watcher.observeHookEvent(
          _event(
            hookEventName: 'UserPromptSubmit',
            payload: <String, Object?>{'transcript_path': transcript.path},
          ),
        );
        await watcher.scanNowForTesting('session-1');
        transcript.writeAsStringSync(
          '{"type":"event_msg","payload":{"type":"task_complete","turn_id":"older-turn","last_agent_message":"old"}}\n',
        );
        await watcher.scanNowForTesting('session-1');
        expect(sink.events, isEmpty);
        transcript.writeAsStringSync(
          '{"type":"event_msg","payload":{"type":"task_complete","turn_id":"new-turn","last_agent_message":"new"}}\n',
          mode: .append,
        );
        await watcher.scanNowForTesting('session-1');
        expect(sink.events, hasLength(1));
        expect(sink.events.single.payload['last_assistant_message'], 'new');
      },
    );

    test('dispatches mixed transcript records without replaying tool calls', () async {
      transcript.writeAsStringSync('');
      watcher.observeHookEvent(
        _event(
          hookEventName: 'UserPromptSubmit',
          payload: <String, Object?>{
            'turn_id': 'turn-1',
            'transcript_path': transcript.path,
          },
        ),
      );
      await watcher.scanNowForTesting('session-1');

      final call = {
        'type': 'response_item',
        'payload': {
          'type': 'function_call',
          'name': 'functions.request_user_input',
          'call_id': 'call-1',
          'arguments': jsonEncode({
            'questions': ['要繼續嗎？😀'],
          }),
        },
      };
      final records = <Object?>[
        null,
        ['invalid root'],
        {
          'type': 'response_item',
          'payload': ['invalid payload'],
        },
        {
          'type': 'event_msg',
          'payload': {
            'type': 'task_complete',
            'turn_id': 'old-turn',
            'last_agent_message': 'old',
          },
        },
        for (var i = 0; i < 1000; i++)
          {
            'type': 'response_item',
            'payload': {
              'type': 'message',
              'content': [
                {'type': 'task_complete', 'text': 'nested record $i'},
              ],
            },
          },
        call,
        call,
        {
          'type': 'response_item',
          'payload': {
            'type': 'function_call_output',
            'call_id': 'call-1',
            'output': 'ok',
          },
        },
        call,
        {
          'type': 'response_item',
          'payload': {'type': 'function_call_output', 'call_id': 'call-1'},
        },
      ];
      transcript.writeAsStringSync(
        records.map(jsonEncode).join('\n') +
            '\n' +
            r'{"type":"event_msg","payload":{"type":"task_complet\u0065","turn_id":"turn-1","last_agent_message":"done"}}' +
            '\n',
        mode: .append,
      );
      await watcher.scanNowForTesting('session-1');
      expect(sink.events.map((event) => event.hookEventName), [
        'PreToolUse',
        'PostToolUse',
        'Stop',
      ]);
      expect(sink.events.first.payload['tool_input'], {
        'questions': ['要繼續嗎？😀'],
      });
      expect(sink.events[1].payload['tool_use_id'], 'call-1');
      expect(sink.events.last.payload['last_assistant_message'], 'done');
      await watcher.scanNowForTesting('session-1');
      expect(sink.events, hasLength(3));
    });

    test('clearTerminal drops the watch for a closed terminal', () async {
      transcript.writeAsStringSync('');
      watcher.observeHookEvent(
        _event(
          hookEventName: 'UserPromptSubmit',
          payload: <String, Object?>{
            'turn_id': 'turn-1',
            'transcript_path': transcript.path,
            'prompt': 'work on it',
          },
        ),
      );
      await watcher.scanNowForTesting('session-1');

      watcher.clearTerminal('session-1');

      transcript.writeAsStringSync(
        '${jsonEncode(<String, Object?>{
          'type': 'response_item',
          'payload': <String, Object?>{
            'type': 'function_call',
            'name': 'request_user_input',
            'call_id': 'call-1',
            'arguments': jsonEncode(<String, Object?>{
              'questions': <Object?>[
                <String, Object?>{'question': 'Still there?'},
              ],
            }),
          },
        })}\n',
        mode: .append,
      );
      await watcher.scanNowForTesting('session-1');

      expect(sink.events, isEmpty);
    });
  });
}

AgentHookEvent _event({
  required String? hookEventName,
  required Map<String, Object?> payload,
}) {
  return AgentHookEvent(
    terminalSessionId: 'session-1',
    workspaceId: 'workspace-1',
    tabId: 'tab-1',
    agentType: .codex,
    hookEventName: hookEventName,
    payload: payload,
  );
}

class _FakeStatusSink implements AgentStatusSink {
  final List<AgentHookEvent> events = <AgentHookEvent>[];

  @override
  void applyHookEvent(AgentHookEvent event) {
    events.add(event);
  }
}
