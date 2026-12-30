import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/presentation/terminal_model_menu_control.dart';
import 'package:alera_web/src/features/workbench/presentation/terminal_pane.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'sidebar_fixture.dart';

class _MenuFixtureClient extends FixtureClient {
  _MenuFixtureClient(super.snapshot, {required this.menuResponse});

  Map<String, Object?> menuResponse;
  final requests = <({String method, Map<String, Object?> payload})>[];
  final eventStream = StreamController<MobileRuntimeEvent>.broadcast(
    sync: true,
  );

  @override
  Stream<MobileRuntimeEvent> get events => eventStream.stream;

  @override
  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
    Duration? timeout,
  ]) async {
    requests.add((method: type, payload: Map<String, Object?>.from(payload)));
    if (type == 'mobile.terminalModel.get') return menuResponse;
    if (type == 'mobile.terminalModel.switch') {
      return const {'saved': true, 'pending': null};
    }
    if (type == 'mobile.terminalModel.cancel') return const {'cancelled': true};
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
  test(
    'web terminal reserves its model control height only for Agent tabs',
    () {
      expect(
        terminalContentTopPadding(isAgentTerminal: true, searching: false),
        40,
      );
      expect(
        terminalContentTopPadding(isAgentTerminal: true, searching: true),
        8,
      );
      expect(
        terminalContentTopPadding(isAgentTerminal: false, searching: false),
        8,
      );
    },
  );

  testWidgets('web model menu is hidden for a non-Agent terminal', (
    tester,
  ) async {
    final client = _MenuFixtureClient(
      snapshotOf(
        projects: [project('p')],
        workspaces: [workspace('ws-1', project: 'p', main: true)],
      ),
      menuResponse: _claudeMenu(),
    );
    addTearDown(client.eventStream.close);
    await tester.pumpWidget(
      ProviderScope(
        overrides: fixtureOverrides(client),
        child: MaterialApp(
          home: Scaffold(
            body: TerminalModelMenuControl(
              client: client,
              runtimeId: fixtureHost,
              workspaceId: 'ws-1',
              tabId: 'tab-1',
              sessionId: 'sess-1',
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.byKey(const Key('terminal-model-chip')), findsNothing);
    expect(
      client.requests.where(
        (request) => request.method.startsWith('mobile.terminalModel.'),
      ),
      isEmpty,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'web model menu displays label, sends switch payload, disables Devin, and avoids narrow overflow',
    (tester) async {
      final client = _MenuFixtureClient(
        snapshotOf(
          projects: [project('p')],
          workspaces: [workspace('ws-1', project: 'p', main: true)],
          agents: const [
            AgentPresenceSummary(
              terminalSessionId: 'sess-1',
              workspaceId: 'ws-1',
              tabId: 'tab-1',
              agentType: 'claude',
              state: 'done',
            ),
          ],
        ),
        menuResponse: _claudeMenu(),
      );
      addTearDown(client.eventStream.close);

      tester.view.physicalSize = const Size(320, 568);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(
        ProviderScope(
          overrides: fixtureOverrides(client),
          child: MaterialApp(
            home: Scaffold(
              body: Align(
                alignment: Alignment.topLeft,
                child: TerminalModelMenuControl(
                  client: client,
                  runtimeId: fixtureHost,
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

      final switches = client.requests.where(
        (r) => r.method == 'mobile.terminalModel.switch',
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

      client.menuResponse = _devinMenu();
      client.eventStream.add(
        const MobileRuntimeEvent('terminalModelChanged', {
          'sessionId': 'sess-1',
        }),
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
