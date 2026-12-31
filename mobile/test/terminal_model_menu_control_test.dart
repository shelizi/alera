import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/terminal/application/agent_presence_controller.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_model_menu_control.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:web_socket_channel/web_socket_channel.dart';

class _PassiveChannel implements WebSocketChannel {
  final _in = StreamController<Object?>.broadcast(sync: true);
  final _out = StreamController<Object?>.broadcast(sync: true);

  @override
  int? get closeCode => null;
  @override
  String? get closeReason => null;
  @override
  String? get protocol => null;
  @override
  Future<void> get ready => Future<void>.value();
  @override
  Stream<Object?> get stream => _in.stream;
  @override
  WebSocketSink get sink => _PassiveSink(_out);
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _PassiveSink implements WebSocketSink {
  _PassiveSink(this._out);
  final StreamController<Object?> _out;

  @override
  void add(Object? data) => _out.add(data);
  @override
  void addError(Object error, [StackTrace? stackTrace]) {}
  @override
  Future<void> addStream(Stream<Object?> stream) => _out.addStream(stream);
  @override
  Future<void> close([int? closeCode, String? closeReason]) => _out.close();
  @override
  Future<void> get done => _out.done;
}

class _FakeMobileClient extends MobileRuntimeClient {
  _FakeMobileClient({required this.menuResponse})
    : super.forTesting(_PassiveChannel());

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
    if (type == 'mobile.terminalModel.get') {
      if (menuResponse.isEmpty) throw StateError('Unknown request.');
      return menuResponse;
    }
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

class _FixedPresence extends AgentPresenceController {
  @override
  Future<List<AgentPresenceSummary>> build(String hostId) async => const [
    AgentPresenceSummary(
      terminalSessionId: 'sess-1',
      workspaceId: 'ws-1',
      tabId: 'tab-1',
      agentType: 'claude',
      state: 'done',
    ),
  ];
}

Future<void> _pumpControl(
  WidgetTester tester,
  _FakeMobileClient client, {
  void Function(String, {required bool available})? onAvailable,
}) async {
  tester.view.physicalSize = const Size(320, 568);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);

  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        workspaceClientProvider('host-1').overrideWith((_) async => client),
        agentPresenceControllerProvider('host-1')
            .overrideWith(_FixedPresence.new),
      ],
      child: MaterialApp(
        home: Scaffold(
          body: Align(
            alignment: Alignment.topLeft,
            child: TerminalModelMenuControl(
              hostId: 'host-1',
              workspaceId: 'ws-1',
              tabId: 'tab-1',
              sessionId: 'sess-1',
              onAvailable: onAvailable,
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('a Host without a model menu needs no room for the pill', (
    tester,
  ) async {
    final client = _FakeMobileClient(menuResponse: const {});
    addTearDown(client.eventStream.close);
    final told = <(String, bool)>[];
    await _pumpControl(
      tester,
      client,
      onAvailable: (session, {required available}) =>
          told.add((session, available)),
    );
    expect(find.byKey(const Key('terminal-model-chip')), findsNothing);
    expect(told, [('sess-1', false)]);

    client.menuResponse = _claudeMenu();
    client.eventStream.add(
      const MobileRuntimeEvent('terminalModelChanged', {'sessionId': 'sess-1'}),
    );
    await tester.pumpAndSettle();
    expect(told.last, ('sess-1', true));
    expect(find.byKey(const Key('terminal-model-chip')), findsOneWidget);
  });

  testWidgets('the pill fits into the room kept above an Agent Terminal', (
    tester,
  ) async {
    final client = _FakeMobileClient(menuResponse: _claudeMenu());
    addTearDown(client.eventStream.close);
    await _pumpControl(tester, client);
    final pill = tester.getSize(find.byKey(const Key('terminal-model-chip')));
    expect(pill.height + 4, lessThanOrEqualTo(terminalModelInset));

    final shown = <String, bool>{};
    await tester.pumpWidget(
      ProviderScope(
        // A new scope: the overrides of one cannot change in number.
        key: UniqueKey(),
        overrides: [
          agentPresenceControllerProvider('host-1')
              .overrideWith(_FixedPresence.new),
        ],
        child: Consumer(
          builder: (_, ref, _) {
            for (final session in ['sess-1', 'other']) {
              shown[session] = watchAgentTerminal(
                ref,
                hostId: 'host-1',
                workspaceId: 'ws-1',
                tabId: 'tab-1',
                sessionId: session,
              );
            }
            return const SizedBox();
          },
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(shown, {'sess-1': true, 'other': false});
  });

  testWidgets(
    'mobile model menu displays label, sends switch payload, disables Devin, and avoids narrow overflow',
    (tester) async {
      final client = _FakeMobileClient(menuResponse: _claudeMenu());
      addTearDown(client.eventStream.close);

      await _pumpControl(tester, client);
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
      await tester.tap(find.text('Opus').last);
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

      // Disabled Agent (Devin) falls back to Model label, shows reason, and disables Send.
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
