import 'dart:async';

import 'package:alera/src/features/agent_status/application/agent_status_controller.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/workbench/presentation/terminal_model_menu_control.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

class _FakeHost extends Fake implements RuntimeHostClient {
  _FakeHost({required this.menuResponse});

  Map<String, Object?> menuResponse;
  final events = StreamController<RuntimeHostEvent>.broadcast(sync: true);
  final requests = <({String method, Map<String, Object?> payload})>[];

  @override
  Stream<RuntimeHostEvent> get runtimeEvents => events.stream;

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
    Duration? timeout,
  ]) async {
    requests.add((method: type, payload: Map<String, Object?>.from(payload)));
    if (type == 'terminalModel.get') {
      if (menuResponse.isEmpty) throw StateError('Unknown request.');
      return menuResponse;
    }
    if (type == 'terminalModel.switch') {
      return const {'saved': true, 'pending': null};
    }
    if (type == 'terminalModel.cancel') return const {'cancelled': true};
    throw StateError('Unexpected RPC: $type');
  }
}

Map<String, Object?> _claudeMenu() => {
  'workspaceId': 'ws-1',
  'tabId': 'tab-1',
  'sessionId': 'sess-1',
  'sessionInstanceId': 1,
  'agentType': 'claude',
  'agentName': 'Claude Code',
  'current': {'model': 'sonnet', 'effort': 'medium', 'source': 'transcript'},
  'supported': {
    'model': true,
    'effort': true,
    'method': 'slashCommand',
    'persistsDefaults': true,
    'readsBack': true,
  },
  'available': {
    'models': [
      {'id': 'sonnet', 'name': 'Sonnet'},
      {'id': 'opus', 'name': 'Opus'},
    ],
    'efforts': ['low', 'medium', 'high', 'max'],
    'complete': true,
    'warming': false,
  },
  'pending': null,
  'lastResult': null,
};

Map<String, Object?> _devinMenu() => {
  'workspaceId': 'ws-1',
  'tabId': 'tab-1',
  'sessionId': 'sess-1',
  'sessionInstanceId': 1,
  'agentType': 'devin',
  'agentName': 'Devin',
  'current': {'model': null, 'effort': null, 'source': 'unknown'},
  'supported': {
    'model': false,
    'effort': false,
    'method': 'unsupported',
    'persistsDefaults': false,
    'readsBack': false,
    'reason': 'Devin CLI cannot be verified for reliable in-session switching without altering config.json.',
  },
  'available': {
    'models': <Object?>[],
    'efforts': <Object?>[],
    'complete': false,
    'warming': false,
  },
  'pending': null,
  'lastResult': null,
};

void main() {
  testWidgets('only an Agent Terminal starts below its model pill', (
    tester,
  ) async {
    Future<double> topOf(AgentStatusEntry? status) async {
      await tester.pumpWidget(
        ProviderScope(
          key: UniqueKey(),
          overrides: [
            agentStatusByTerminalSessionProvider('sess-1')
                .overrideWithValue(status),
          ],
          child: const MaterialApp(
            home: TerminalModelInset(
              sessionId: 'sess-1',
              child: SizedBox.expand(key: Key('content')),
            ),
          ),
        ),
      );
      return tester.getTopLeft(find.byKey(const Key('content'))).dy;
    }

    expect(await topOf(null), 0);
    expect(
      await topOf(
        AgentStatusEntry(
          terminalSessionId: 'sess-1',
          workspaceId: 'ws-1',
          tabId: 'tab-1',
          agentType: AgentType.claude,
          state: AgentStatusState.done,
          prompt: '',
          updatedAt: DateTime.utc(2026),
          stateStartedAt: DateTime.utc(2026),
        ),
      ),
      TerminalModelInset.height,
    );
  });

  testWidgets('no room is kept when the Host has no model menu', (
    tester,
  ) async {
    final host = _FakeHost(menuResponse: const {});
    addTearDown(host.events.close);
    var shown = true;
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          runtimeHostClientProvider.overrideWithValue(host),
          agentStatusByTerminalSessionProvider('sess-1').overrideWithValue(
            AgentStatusEntry(
              terminalSessionId: 'sess-1',
              workspaceId: 'ws-1',
              tabId: 'tab-1',
              agentType: AgentType.claude,
              state: AgentStatusState.done,
              prompt: '',
              updatedAt: DateTime.utc(2026),
              stateStartedAt: DateTime.utc(2026),
            ),
          ),
        ],
        child: MaterialApp(
          home: Scaffold(
            body: StatefulBuilder(
              builder: (_, setState) => Stack(
                children: [
                  TerminalModelInset(
                    sessionId: 'sess-1',
                    available: shown,
                    child: const SizedBox.expand(key: Key('content')),
                  ),
                  TerminalModelMenuControl(
                    workspaceId: 'ws-1',
                    tabId: 'tab-1',
                    sessionId: 'sess-1',
                    onAvailable: (_, {required bool available}) =>
                        setState(() => shown = available),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
    double top() => tester.getTopLeft(find.byKey(const Key('content'))).dy;
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('terminal-model-chip')), findsNothing);
    expect(top(), 0);

    // The Host was replaced by a newer one.
    host.menuResponse = _claudeMenu();
    host.events.add(
      const RuntimeHostEvent('terminalModelChanged', {'sessionId': 'sess-1'}),
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('terminal-model-chip')), findsOneWidget);
    expect(top(), TerminalModelInset.height);
  });

  testWidgets(
    'classic model menu displays label, sends switch payload, disables Devin, and avoids narrow overflow',
    (tester) async {
      final host = _FakeHost(menuResponse: _claudeMenu());
      addTearDown(host.events.close);

      tester.view.physicalSize = const Size(320, 568);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            runtimeHostClientProvider.overrideWithValue(host),
            agentStatusByTerminalSessionProvider('sess-1').overrideWithValue(
              AgentStatusEntry(
                terminalSessionId: 'sess-1',
                workspaceId: 'ws-1',
                tabId: 'tab-1',
                agentType: AgentType.claude,
                state: AgentStatusState.done,
                prompt: '',
                updatedAt: DateTime.utc(2026),
                stateStartedAt: DateTime.utc(2026),
              ),
            ),
          ],
          child: const MaterialApp(
            home: Scaffold(
              body: Align(
                alignment: Alignment.topLeft,
                child: TerminalModelMenuControl(
                  workspaceId: 'ws-1',
                  tabId: 'tab-1',
                  sessionId: 'sess-1',
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.text('sonnet · medium'), findsOneWidget);
      expect(tester.takeException(), isNull);

      await tester.tap(find.byKey(const Key('terminal-model-chip')));
      await tester.pumpAndSettle();
      expect(
        find.text('Claude Code · Model and Thinking Level'),
        findsOneWidget,
      );
      expect(find.text('low'), findsOneWidget);
      expect(find.text('high'), findsOneWidget);
      expect(tester.takeException(), isNull);

      await tester.tap(find.byKey(const Key('terminal-model-dropdown')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Opus (opus)').last);
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('terminal-effort-high')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('terminal-model-send')));
      await tester.pumpAndSettle();

      final switches = host.requests.where(
        (r) => r.method == 'terminalModel.switch',
      );
      expect(switches.length, 1);
      expect(switches.first.payload, {
        'workspaceId': 'ws-1',
        'tabId': 'tab-1',
        'sessionId': 'sess-1',
        'model': 'opus',
        'effort': 'high',
      });
      expect(tester.takeException(), isNull);

      host.menuResponse = _devinMenu();
      host.events.add(
        const RuntimeHostEvent('terminalModelChanged', {'sessionId': 'sess-1'}),
      );
      await tester.pumpAndSettle();
      expect(find.text('Model'), findsOneWidget);

      await tester.tap(find.byKey(const Key('terminal-model-chip')));
      await tester.pumpAndSettle();
      expect(find.textContaining('config.json'), findsOneWidget);
      final send = tester.widget<FilledButton>(
        find.byKey(const Key('terminal-model-send')),
      );
      expect(send.onPressed, isNull);
      expect(tester.takeException(), isNull);
    },
  );
}
