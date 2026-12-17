import 'package:alera/src/features/agent_status/application/agent_status_controller.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/agent_status/domain/agent_context_overview.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

part 'grok_agent_status_controller_test_cases.dart';
part 'agy_agent_status_controller_test_cases.dart';
part 'agent_status_snapshot_test_cases.dart';
part 'agent_status_controller_test_harness.dart';

void main() {
  group('AgentStatusController', () {
    late List<DateTime> times;
    late ProviderContainer container;

    setUp(() {
      times = <DateTime>[
        DateTime.utc(2026, 5, 26, 1),
        DateTime.utc(2026, 5, 26, 1, 1),
        DateTime.utc(2026, 5, 26, 1, 2),
        DateTime.utc(2026, 5, 26, 1, 3),
        DateTime.utc(2026, 5, 26, 1, 4),
        DateTime.utc(2026, 5, 26, 1, 5),
        DateTime.utc(2026, 5, 26, 1, 6),
        DateTime.utc(2026, 5, 26, 1, 7),
        DateTime.utc(2026, 5, 26, 1, 8),
        DateTime.utc(2026, 5, 26, 1, 9),
        DateTime.utc(2026, 5, 26, 1, 10),
        DateTime.utc(2026, 5, 26, 1, 11),
      ];
      var index = 0;
      container = ProviderContainer(
        overrides: [
          agentStatusClockProvider.overrideWithValue(() => times[index++]),
        ],
      );
      addTearDown(container.dispose);
    });

    _registerGrokAgentStatusControllerTests(() => container);
    _registerAgyAgentStatusControllerTests(() => container);
    _registerAgentStatusSnapshotTests(() => container);

    test(
      'hook burst publishes once and preserves prior snapshots and reports',
      () {
        final at = DateTime.utc(2026, 5, 26, 2);
        final batchContainer = ProviderContainer(
          overrides: [agentStatusClockProvider.overrideWithValue(() => at)],
        );
        final serialContainer = ProviderContainer(
          overrides: [agentStatusClockProvider.overrideWithValue(() => at)],
        );
        addTearDown(batchContainer.dispose);
        addTearDown(serialContainer.dispose);
        final batch = batchContainer.read(
          agentStatusControllerProvider.notifier,
        );
        final serial = serialContainer.read(
          agentStatusControllerProvider.notifier,
        );
        AgentHookEvent hook(
          String id,
          String name,
          Map<String, Object?> payload,
        ) => AgentHookEvent(
          terminalSessionId: id,
          workspaceId: 'workspace-$id',
          tabId: 'tab-$id',
          agentType: id == 'closed' ? AgentType.copilot : AgentType.codex,
          hookEventName: name,
          payload: payload,
        );
        final initial = [
          for (var i = 0; i < 100; i++)
            hook('idle-$i', 'UserPromptSubmit', {'prompt': 'Idle task $i'}),
          hook('closed', 'userPromptSubmitted', {'prompt': 'Closing'}),
          hook('interrupted', 'UserPromptSubmit', {'prompt': 'Interrupting'}),
        ];
        batch.applyHookEvents(initial);
        serial.applyHookEvents(initial);
        final old = batchContainer.read(agentStatusControllerProvider);
        var updates = 0;
        final subscription = batchContainer.listen(
          agentStatusControllerProvider,
          (_, _) {
            updates++;
          },
        );
        addTearDown(subscription.close);

        final events = [
          hook('closed', 'SessionEnd', {}),
          hook('interrupted', 'Interrupt', {}),
          hook('active', 'UserPromptSubmit', {
            'prompt': 'Run regression tests',
          }),
          for (var i = 0; i < 200; i++)
            hook('active', 'PostToolUse', {
              'tool_name': 'Bash',
              'tool_response': {'message': 'Output $i'},
            }),
          hook('active', 'Stop', {
            'last_agent_message': 'All regressions passed.',
          }),
          hook('interrupted', 'UserPromptSubmit', {'prompt': 'Retry'}),
        ];
        batch.applyHookEvents(events);
        for (final event in events) {
          serial.applyHookEvent(event);
        }
        final next = batchContainer.read(agentStatusControllerProvider);
        expect(updates, 1);
        expect(next, serialContainer.read(agentStatusControllerProvider));
        expect(old, hasLength(102));
        expect(old['closed'], isNotNull);
        expect(old['active'], isNull);
        expect(next['closed'], isNull);
        expect(next['interrupted']!.prompt, 'Retry');
        for (var i = 0; i < 100; i++) {
          expect(next['idle-$i'], same(old['idle-$i']));
        }
        final context = AgentContextOverview.fromRaw(
          next['active']!.contextOverview,
        );
        expect(context.progress, 'All regressions passed.');
        expect(
          context.timeline.where((event) => event.kind == 'report'),
          hasLength(1),
        );
      },
    );

    test('1000 tool updates reuse the same immutable Context snapshot', () {
      final at = DateTime.utc(2026, 11, 24);
      final burstContainer = ProviderContainer(
        overrides: [agentStatusClockProvider.overrideWithValue(() => at)],
      );
      addTearDown(burstContainer.dispose);
      final controller = burstContainer.read(
        agentStatusControllerProvider.notifier,
      );
      AgentStatusEntry current() =>
          burstContainer.read(agentStatusControllerProvider)['session-1']!;
      controller.applyHookEvent(
        _event(
          agentType: .codex,
          hookEventName: 'UserPromptSubmit',
          payload: {'prompt': 'Optimize context'},
        ),
      );
      final snapshot = current().contextOverview;
      final view = AgentContextOverview.fromRaw(snapshot);
      for (var i = 0; i < 1000; i++) {
        controller.applyHookEvent(
          _event(
            agentType: .codex,
            hookEventName: 'PreToolUse',
            payload: {
              'tool_name': 'Bash',
              'tool_input': {'command': 'step $i'},
            },
          ),
        );
        expect(current().contextOverview, same(snapshot));
        expect(
          AgentContextOverview.fromRaw(current().contextOverview),
          same(view),
        );
      }
      controller.applyHookEvent(
        _event(
          agentType: .codex,
          hookEventName: 'Stop',
          payload: {'last_agent_message': 'Finished the context optimization'},
        ),
      );
      expect(current().contextOverview, isNot(same(snapshot)));
      expect(
        AgentContextOverview.fromRaw(current().contextOverview).progress,
        'Finished the context optimization',
      );
      expect(view.progress, isEmpty);

      final completed = current().contextOverview;
      controller.applyHookEvent(
        _event(
          agentType: .codex,
          hookEventName: 'Stop',
          payload: {'last_agent_message': 'Finished the context optimization'},
        ),
      );
      expect(current().contextOverview, same(completed));
    });

    test(
      'Context timeline records only completed Codex replies, not tool output',
      () {
        final controller = container.read(
          agentStatusControllerProvider.notifier,
        );
        controller.applyHookEvent(
          _event(
            agentType: .codex,
            hookEventName: 'UserPromptSubmit',
            payload: <String, Object?>{'prompt': '改善 Agent Context'},
          ),
        );
        controller.applyHookEvent(
          _event(
            agentType: .codex,
            hookEventName: 'PostToolUse',
            payload: <String, Object?>{
              'tool_name': 'Bash',
              'tool_response': <String, Object?>{
                'message': 'PRIVATE TOOL OUTPUT',
              },
            },
          ),
        );
        var entry = container.read(agentStatusControllerProvider)['session-1']!;
        var context = AgentContextOverview.fromRaw(entry.contextOverview);
        expect(context.progress, isEmpty);
        expect(context.timeline.where((e) => e.kind == 'report'), isEmpty);

        controller.applyHookEvent(
          _event(
            agentType: .codex,
            hookEventName: 'Stop',
            payload: <String, Object?>{'last_agent_message': '已完成摘要流程第一輪，測試通過'},
          ),
        );
        entry = container.read(agentStatusControllerProvider)['session-1']!;
        context = AgentContextOverview.fromRaw(entry.contextOverview);
        expect(context.progress, '已完成摘要流程第一輪，測試通過');
        expect(context.timeline.first.kind, 'report');
        expect(context.timeline.first.text, contains('第一輪'));

        controller.applyHookEvent(
          _event(
            agentType: .codex,
            hookEventName: 'UserPromptSubmit',
            payload: <String, Object?>{'prompt': '補上跨分頁進度時間線'},
          ),
        );
        controller.applyHookEvent(
          _event(
            agentType: .codex,
            hookEventName: 'Stop',
            payload: <String, Object?>{'last_agent_message': '第二輪已補時間線與回覆'},
          ),
        );
        context = AgentContextOverview.fromRaw(
          container
              .read(agentStatusControllerProvider)['session-1']!
              .contextOverview,
        );
        expect(context.goal, contains('改善 Agent Context'));
        expect(context.goal, contains('補上跨分頁進度時間線'));
        expect(context.progress, '第二輪已補時間線與回覆');
        expect(context.timeline.where((e) => e.kind == 'report'), hasLength(2));
        expect(
          context.timeline.any((e) => e.text.contains('PRIVATE TOOL OUTPUT')),
          isFalse,
        );
      },
    );

    test('normalizes Codex events and preserves state start time', () {
      final controller = container.read(agentStatusControllerProvider.notifier);

      controller.applyHookEvent(
        _event(
          agentType: .codex,
          hookEventName: 'UserPromptSubmit',
          payload: <String, Object?>{'prompt': 'make a plan'},
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .codex,
          hookEventName: 'PreToolUse',
          payload: <String, Object?>{
            'tool_name': 'Bash',
            'tool_input': <String, Object?>{'command': 'flutter analyze'},
          },
        ),
      );

      final entry = container.read(agentStatusControllerProvider)['session-1']!;
      expect(entry.state, AgentStatusState.working);
      expect(entry.prompt, 'make a plan');
      expect(entry.toolName, 'Bash');
      expect(entry.toolInput, 'flutter analyze');
      expect(entry.updatedAt, times[1]);
      expect(entry.stateStartedAt, times[0]);
      expect(
        container.read(agentStatusByTerminalSessionProvider('session-1')),
        same(entry),
      );
      expect(
        container.read(agentStatusByTerminalSessionProvider('missing')),
        isNull,
      );
    });

    test('normalizes human input tool use as waiting', () {
      final controller = container.read(agentStatusControllerProvider.notifier);

      controller.applyHookEvent(
        _event(
          agentType: .codex,
          hookEventName: 'PreToolUse',
          payload: <String, Object?>{
            'tool_name': 'functions.request_user_input',
            'tool_input': <String, Object?>{'question': 'Approve command?'},
          },
        ),
      );

      var entry = container.read(agentStatusControllerProvider)['session-1']!;
      expect(entry.state, AgentStatusState.waiting);
      expect(entry.toolName, 'functions.request_user_input');
      expect(entry.toolInput, 'Approve command?');

      controller.applyHookEvent(
        _event(
          agentType: .codex,
          hookEventName: 'PreToolUse',
          payload: <String, Object?>{
            'tool_name': 'request_user_input',
            'tool_input': <String, Object?>{
              'questions': <Object?>[
                <String, Object?>{'question': 'Which path should I use?'},
              ],
            },
          },
        ),
      );

      entry = container.read(agentStatusControllerProvider)['session-1']!;
      expect(entry.state, AgentStatusState.waiting);
      expect(entry.toolName, 'request_user_input');
      expect(entry.toolInput, 'Which path should I use?');

      controller.applyHookEvent(
        _event(
          agentType: .codex,
          hookEventName: 'PreToolUse',
          payload: <String, Object?>{
            'toolCall': <String, Object?>{
              'name': 'request_user_input',
              'args': <String, Object?>{
                'questions': <Object?>[
                  <String, Object?>{'question': 'Which implementation option?'},
                ],
              },
            },
          },
        ),
      );

      entry = container.read(agentStatusControllerProvider)['session-1']!;
      expect(entry.state, AgentStatusState.waiting);
      expect(entry.toolName, 'request_user_input');
      expect(entry.toolInput, 'Which implementation option?');

      controller.applyHookEvent(
        _event(
          agentType: .codex,
          hookEventName: 'PreToolUse',
          payload: <String, Object?>{
            'tool_name': 'functions.request_approval',
            'tool_input': <String, Object?>{
              'command': 'flutter test',
              'reason': 'Run the focused suite.',
            },
          },
        ),
      );

      entry = container.read(agentStatusControllerProvider)['session-1']!;
      expect(entry.state, AgentStatusState.waiting);
      expect(entry.toolName, 'functions.request_approval');
      expect(entry.toolInput, 'flutter test');

      controller.applyHookEvent(
        _event(
          agentType: .codex,
          hookEventName: 'PreToolUse',
          payload: <String, Object?>{
            'tool_name': 'request_permissions',
            'tool_input': <String, Object?>{
              'reason': 'Need workspace write access.',
            },
          },
        ),
      );

      entry = container.read(agentStatusControllerProvider)['session-1']!;
      expect(entry.state, AgentStatusState.waiting);
      expect(entry.toolName, 'request_permissions');
      expect(entry.toolInput, 'Need workspace write access.');

      controller.applyHookEvent(
        _event(
          agentType: .codex,
          hookEventName: 'PermissionRequest',
          payload: <String, Object?>{'tool_name': 'Bash'},
        ),
      );

      entry = container.read(agentStatusControllerProvider)['session-1']!;
      expect(entry.state, AgentStatusState.waiting);

      controller.applyHookEvent(
        _event(
          agentType: .claude,
          hookEventName: 'PreToolUse',
          payload: <String, Object?>{
            'tool_name': 'askUser',
            'tool_input': <String, Object?>{'question': 'Which target?'},
          },
        ),
      );

      entry = container.read(agentStatusControllerProvider)['session-1']!;
      expect(entry.state, AgentStatusState.waiting);
      expect(entry.agentType, AgentType.codex);
      expect(entry.toolName, 'askUser');
      expect(entry.toolInput, 'Which target?');
    });

    test('normalizes waiting, done, and Claude interrupt states', () {
      final controller = container.read(agentStatusControllerProvider.notifier);

      controller.applyHookEvent(
        _event(
          agentType: .claude,
          hookEventName: 'PermissionRequest',
          payload: <String, Object?>{
            'prompt': 'edit files',
            'tool_name': 'Edit',
            'tool_input': <String, Object?>{'file_path': 'lib/main.dart'},
          },
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .claude,
          hookEventName: 'Stop',
          payload: <String, Object?>{
            'is_interrupt': true,
            'last_assistant_message': 'Cancelled by user.',
          },
        ),
      );

      expect(container.read(agentStatusControllerProvider), isEmpty);
    });

    test('normalizes Claude failure completion as done without interrupt', () {
      final controller = container.read(agentStatusControllerProvider.notifier);

      controller.applyHookEvent(
        _event(
          agentType: .claude,
          hookEventName: 'UserPromptSubmit',
          payload: <String, Object?>{'prompt': 'retry deployment'},
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .claude,
          hookEventName: 'StopFailure',
          payload: <String, Object?>{'error': 'rate limit'},
        ),
      );

      final entry = container.read(agentStatusControllerProvider)['session-1']!;
      expect(entry.state, AgentStatusState.done);
      expect(entry.interrupted, isNot(true));
    });

    test('normalizes Codex interrupt and session end states', () {
      final controller = container.read(agentStatusControllerProvider.notifier);

      controller.applyHookEvent(
        _event(
          agentType: .codex,
          hookEventName: 'UserPromptSubmit',
          payload: <String, Object?>{'prompt': 'run tests'},
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .codex,
          hookEventName: 'Interrupt',
          payload: <String, Object?>{},
        ),
      );

      expect(container.read(agentStatusControllerProvider), isEmpty);

      controller.applyHookEvent(
        _event(
          agentType: .codex,
          hookEventName: 'SessionEnd',
          payload: <String, Object?>{},
        ),
      );
      expect(container.read(agentStatusControllerProvider), isEmpty);

      controller.applyHookEvent(
        _event(
          agentType: .codex,
          hookEventName: 'UserPromptSubmit',
          payload: <String, Object?>{'prompt': 'continue'},
        ),
      );
      final entry = container.read(agentStatusControllerProvider)['session-1']!;
      expect(entry.state, AgentStatusState.working);
      expect(entry.prompt, 'continue');
    });

    test('normalizes Copilot blocked and done states', () {
      final controller = container.read(agentStatusControllerProvider.notifier);

      controller.applyHookEvent(
        _event(
          agentType: .copilot,
          hookEventName: 'userPromptSubmitted',
          payload: <String, Object?>{'prompt': 'deploy the app'},
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .copilot,
          hookEventName: 'Notification',
          payload: <String, Object?>{
            'notificationType': 'elicitation_dialog',
            'message': 'Which environment?',
          },
        ),
      );

      var entry = container.read(agentStatusControllerProvider)['session-1']!;
      expect(entry.state, AgentStatusState.blocked);
      expect(entry.prompt, 'deploy the app');
      expect(entry.lastAssistantMessage, 'Which environment?');

      controller.applyHookEvent(
        _event(
          agentType: .copilot,
          hookEventName: 'Stop',
          payload: <String, Object?>{'lastAssistantMessage': 'Done.'},
        ),
      );

      entry = container.read(agentStatusControllerProvider)['session-1']!;
      expect(entry.state, AgentStatusState.done);
      expect(entry.lastAssistantMessage, 'Done.');

      controller.applyHookEvent(
        _event(
          agentType: .copilot,
          hookEventName: 'SessionEnd',
          payload: <String, Object?>{},
        ),
      );

      expect(
        container.read(agentStatusControllerProvider).containsKey('session-1'),
        isFalse,
      );
    });

    test('normalizes Cursor tool, waiting, done, and response states', () {
      final controller = container.read(agentStatusControllerProvider.notifier);

      controller.applyHookEvent(
        _event(
          agentType: .cursor,
          hookEventName: 'beforeSubmitPrompt',
          payload: <String, Object?>{'prompt': 'ship cursor'},
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .cursor,
          hookEventName: 'preToolUse',
          payload: <String, Object?>{
            'tool_name': 'Edit',
            'tool_input': <String, Object?>{'file_path': 'lib/main.dart'},
          },
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .cursor,
          hookEventName: 'postToolUseFailure',
          payload: <String, Object?>{'error_message': 'Patch failed.'},
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .cursor,
          hookEventName: 'beforeMCPExecution',
          payload: <String, Object?>{'url': 'https://example.test/mcp'},
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .cursor,
          hookEventName: 'stop',
          payload: <String, Object?>{'status': 'completed'},
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .cursor,
          hookEventName: 'afterAgentResponse',
          payload: <String, Object?>{'text': 'Final response.'},
        ),
      );

      final entry = container.read(agentStatusControllerProvider)['session-1']!;
      expect(entry.state, AgentStatusState.done);
      expect(entry.prompt, 'ship cursor');
      expect(entry.toolName, 'MCP');
      expect(entry.toolInput, 'https://example.test/mcp');
      expect(entry.lastAssistantMessage, 'Final response.');
      expect(entry.interrupted, isNot(true));
      expect(entry.stateStartedAt, times[4]);
    });

    test('clears Cursor explicit interrupted completion', () {
      final controller = container.read(agentStatusControllerProvider.notifier);

      controller.applyHookEvent(
        _event(
          agentType: .cursor,
          hookEventName: 'beforeSubmitPrompt',
          payload: <String, Object?>{'prompt': 'ship cursor'},
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .cursor,
          hookEventName: 'stop',
          payload: <String, Object?>{'status': 'interrupted'},
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .cursor,
          hookEventName: 'afterAgentResponse',
          payload: <String, Object?>{'text': 'late response'},
        ),
      );

      expect(container.read(agentStatusControllerProvider), isEmpty);
    });

    test('clears Amp cancelled completion', () {
      final controller = container.read(agentStatusControllerProvider.notifier);

      controller.applyHookEvent(
        _event(
          agentType: .amp,
          hookEventName: 'agent.start',
          payload: <String, Object?>{'message': 'ship amp'},
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .amp,
          hookEventName: 'agent.end',
          payload: <String, Object?>{'status': 'cancelled'},
        ),
      );

      expect(container.read(agentStatusControllerProvider), isEmpty);
    });

    test('normalizes OpenCode message, waiting, and idle states', () {
      final controller = container.read(agentStatusControllerProvider.notifier);

      controller.applyHookEvent(
        _event(
          agentType: .opencode,
          hookEventName: 'MessagePart',
          payload: <String, Object?>{'role': 'user', 'text': 'ship status'},
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .opencode,
          hookEventName: 'MessagePart',
          payload: <String, Object?>{
            'role': 'assistant',
            'text': 'Working on it.',
          },
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .opencode,
          hookEventName: 'AskUserQuestion',
          payload: <String, Object?>{},
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .opencode,
          hookEventName: 'SessionIdle',
          payload: <String, Object?>{},
        ),
      );

      final entry = container.read(agentStatusControllerProvider)['session-1']!;
      expect(entry.state, AgentStatusState.done);
      expect(entry.prompt, 'ship status');
      expect(entry.lastAssistantMessage, 'Working on it.');
      expect(entry.stateStartedAt, times[3]);
    });

    test('Pi requires explicit input readiness and tracks blocking UI', () {
      final controller = container.read(agentStatusControllerProvider.notifier);
      void apply(String name, Map<String, Object?> payload) {
        controller.applyHookEvent(
          _event(agentType: .pi, hookEventName: name, payload: payload),
        );
      }

      AgentStatusState state() =>
          container.read(agentStatusControllerProvider)['session-1']!.state;
      apply('session_start', {});
      expect(state(), AgentStatusState.working);
      apply('session_start', {'inputReady': true});
      expect(state(), AgentStatusState.done);
      apply('ui_prompt_start', {});
      expect(state(), AgentStatusState.waiting);
      apply('agent_settled', {'waitingForInput': true});
      expect(state(), AgentStatusState.waiting);
      apply('ui_prompt_end', {'inputReady': false});
      expect(state(), AgentStatusState.working);
      apply('ui_prompt_end', {'inputReady': true});
      expect(state(), AgentStatusState.done);
    });

    test('normalizes Pi prompt, tool, assistant, and done states', () {
      final controller = container.read(agentStatusControllerProvider.notifier);

      controller.applyHookEvent(
        _event(
          agentType: .pi,
          hookEventName: 'before_agent_start',
          payload: <String, Object?>{'prompt': 'rename helper'},
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .pi,
          hookEventName: 'tool_call',
          payload: <String, Object?>{
            'tool_name': 'bash',
            'tool_input': <String, Object?>{'command': 'flutter test'},
          },
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .pi,
          hookEventName: 'message_end',
          payload: <String, Object?>{'role': 'assistant', 'text': 'Done.'},
        ),
      );
      controller.applyHookEvent(
        _event(
          agentType: .pi,
          hookEventName: 'agent_end',
          payload: <String, Object?>{},
        ),
      );

      var entry = container.read(agentStatusControllerProvider)['session-1']!;
      expect(entry.state, AgentStatusState.working);

      controller.applyHookEvent(
        _event(
          agentType: .pi,
          hookEventName: 'agent_settled',
          payload: <String, Object?>{},
        ),
      );

      entry = container.read(agentStatusControllerProvider)['session-1']!;
      expect(entry.state, AgentStatusState.done);
      expect(entry.prompt, 'rename helper');
      expect(entry.toolName, 'bash');
      expect(entry.toolInput, 'flutter test');
      expect(entry.lastAssistantMessage, 'Done.');

      controller.applyHookEvent(
        _event(
          agentType: .pi,
          hookEventName: 'session_shutdown',
          payload: <String, Object?>{},
        ),
      );

      expect(
        container.read(agentStatusControllerProvider).containsKey('session-1'),
        isFalse,
      );
    });
  });
}
