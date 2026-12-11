import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

const session = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa';
const generation = 'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb';
const turn = 'cccccccc-cccc-4ccc-8ccc-cccccccccccc';
const access = <String, Object?>{
  'enabled': true,
  'mode': 'control',
  'canControl': true,
  'canReview': false,
  'providers': ['claude', 'codex'],
  'defaultProvider': 'claude',
  'mcpEnabled': true,
};
ManagementJson record() => {
  'id': session,
  'title': 'Daily management',
  'provider': 'claude',
  'revision': 1,
  'pinned': false,
  'archived': false,
  'nativeSessionBound': true,
  'launchAttempted': true,
};
ManagementJson live() => {
  'phase': 'ready',
  'generation': generation,
  'managementSessionId': session,
  'latestCursor': 0,
  'historySavedThroughCursor': 0,
  'pendingApprovals': 1,
};
ManagementJson view() => {
  'record': record(),
  'live': live(),
  'canResume': true,
  'recoveryRequired': false,
};

class Fixture {
  ManagementJson? action;
  ManagementJson? permission;
  bool receiptArchive = false;
  List<ManagementJson> savedReceipts = [];
  bool stopped = false;
  String? phaseOverride;
  String? shutdownOutcome;
  String? failureStage;
  ManagementJson currentView() {
    final v = view();
    final state = managementJson(v['live']);
    if (action != null) {
      state['actions'] = [action!];
    }
    if (permission != null) {
      state['phase'] = 'running';
      state['turnId'] = turn;
      state['permissions'] = [permission!];
    }
    if (stopped) {
      state['phase'] = 'stopped';
      state.remove('generation');
    }
    if (phaseOverride != null) state['phase'] = phaseOverride;
    if (shutdownOutcome != null) state['shutdownOutcome'] = shutdownOutcome;
    if (failureStage != null) state['failureStage'] = failureStage;
    v['live'] = state;
    v['recentActionReceipts'] = savedReceipts;
    if (receiptArchive) v['receiptArchiveVersion'] = 1;
    return v;
  }

  final requests = <(String, ManagementJson)>[];
  late final client = ManagementAgentClient.mobile((method, payload, _) async {
    requests.add((method, payload));
    return switch (method) {
      'mobile.management.sessions' => {
        'items': [currentView()],
      },
      'mobile.management.sessionStatus' => currentView(),
      'mobile.management.actionReceipts' => {
        'managementSessionId': session,
        'items': [
          if (payload['actionId'] == null ||
              payload['actionId'] == 'dddddddd-dddd-4ddd-8ddd-dddddddddddd')
            if (payload['beforeActionId'] != null)
              {
                'actionId': 'eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee',
                'actionKind': 'settings',
                'status': 'applied',
                'note': 'Older receipt',
              }
            else
              {
                'actionId': 'dddddddd-dddd-4ddd-8ddd-dddddddddddd',
                'actionKind': 'agentMessage',
                'status': 'delivered',
                'note': 'Latest receipt',
              },
        ],
        'hasOlder':
            payload['beforeActionId'] == null && payload['actionId'] == null,
        'cursorExpired': false,
        'nextBeforeActionId':
            payload['beforeActionId'] == null && payload['actionId'] == null
            ? 'dddddddd-dddd-4ddd-8ddd-dddddddddddd'
            : null,
      },
      'mobile.management.sessionHistory' => {
        'managementSessionId': session,
        'items': [],
        'nextBeforeSequence': null,
        'latestSequence': null,
        'hasOlder': false,
        'historyPruned': false,
        'nextSequence': payload['afterSequence'] ?? 0,
        'hasMore': false,
      },
      'mobile.management.prompt' => {'accepted': true, 'turnId': turn},
      'mobile.management.stop' => {
        'phase': phaseOverride = 'stopping',
        'shutdownOutcome': shutdownOutcome = 'pending',
      },
      'mobile.management.startSession' => {'phase': phaseOverride = 'starting'},
      'mobile.management.events' => {
        'generation': generation,
        'items': [],
        'historyGap': false,
        'firstCursor': 1,
        'nextCursor': 0,
        'latestCursor': 0,
        'hasMore': false,
      },
      'mobile.management.permission' => {'accepted': true},
      'mobile.management.actionDecision' => action = {
        ...action!,
        'status': 'queued',
        'result': {
          'note': 'Waiting for PTY acknowledgment.',
          'agentCompleted': false,
        },
      },
      _ => throw StateError('Unexpected request: $method'),
    };
  });
  final memory = ManagementSessionMemory();
}

Widget panel(
  Fixture f, {
  required ManagementJson policy,
  bool connected = true,
  bool expanded = false,
  double scale = 1.0,
}) => MaterialApp(
  home: MediaQuery(
    data: MediaQueryData(textScaler: TextScaler.linear(scale)),
    child: Scaffold(
      body: Center(
        child: SizedBox(
          width: expanded ? 900 : 400,
          height: expanded ? 720 : 520,
          child: ManagementAgentPanel(
            client: f.client,
            memory: f.memory,
            mobileAccess: policy,
            connected: connected,
            expanded: expanded,
            onClose: () {},
            onToggleSize: () {},
          ),
        ),
      ),
    ),
  ),
);
Future<void> settle(WidgetTester tester) async {
  for (var i = 0; i < 8; i++) {
    await tester.pump(const Duration(milliseconds: 20));
  }
}

Future<void> disposePanel(WidgetTester tester) async {
  await tester.pumpWidget(const SizedBox.shrink());
  await tester.pump();
}

void main() {
  testWidgets('Stop preserves original identity and reports forced exit', (
    tester,
  ) async {
    final f = Fixture();
    tester.view.physicalSize = const Size(1024, 900);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    await tester.pumpWidget(panel(f, policy: access, expanded: true));
    await settle(tester);
    final stop = find.widgetWithText(TextButton, 'Stop');
    await tester.ensureVisible(stop);
    await tester.tap(stop);
    await settle(tester);
    expect(
      f.requests.where((r) => r.$1 == 'mobile.management.stop').single.$2,
      {'managementSessionId': session, 'generation': generation},
    );
    expect(
      find.text('Closing adapter and preserving the original conversation…'),
      findsOneWidget,
    );
    expect(
      tester
          .widget<TextButton>(find.widgetWithText(TextButton, 'Stopping…'))
          .onPressed,
      isNull,
    );
    f.stopped = true;
    f.phaseOverride = 'stopped';
    f.shutdownOutcome = 'forced';
    await tester.pump(const Duration(seconds: 2));
    await settle(tester);
    expect(
      find.textContaining(
        'Adapter exit was not confirmed graceful: forced termination',
      ),
      findsOneWidget,
    );
    final resume = find.widgetWithText(FilledButton, 'Resume');
    await tester.ensureVisible(resume);
    await tester.tap(resume);
    await settle(tester);
    expect(
      f.requests
          .where((r) => r.$1 == 'mobile.management.startSession')
          .single
          .$2,
      {'managementSessionId': session},
    );
    expect(
      f.requests.where((r) => r.$1 == 'mobile.management.createSession'),
      isEmpty,
    );
    expect(tester.takeException(), isNull);
    await disposePanel(tester);
  });
  testWidgets('failed native load retains history and retries exact session', (
    tester,
  ) async {
    final f = Fixture()
      ..phaseOverride = 'failed'
      ..failureStage = 'sessionLoad'
      ..shutdownOutcome = 'exitedWithError';
    await tester.pumpWidget(panel(f, policy: access, expanded: true));
    await settle(tester);
    expect(
      find.textContaining('Original session could not be loaded.'),
      findsOneWidget,
    );
    expect(find.textContaining('nonzero exit'), findsOneWidget);
    final resume = find.widgetWithText(FilledButton, 'Resume');
    await tester.ensureVisible(resume);
    await tester.tap(resume);
    await settle(tester);
    expect(
      f.requests
          .where((r) => r.$1 == 'mobile.management.startSession')
          .single
          .$2,
      {'managementSessionId': session},
    );
    expect(
      f.requests.where((r) => r.$1 == 'mobile.management.createSession'),
      isEmpty,
    );
    expect(tester.takeException(), isNull);
    await disposePanel(tester);
  });
  testWidgets('correlated permission allows only exact one-time decision', (
    tester,
  ) async {
    final f = Fixture()
      ..permission = {
        'key': 'dddddddd-dddd-4ddd-8ddd-dddddddddddd',
        'params': {
          'toolCall': {'toolCallId': 'call'},
          'options': [
            {'optionId': 'once', 'name': 'Allow once', 'kind': 'allow_once'},
            {
              'optionId': 'always',
              'name': 'Always allow',
              'kind': 'allow_always',
            },
            {'optionId': 'deny', 'name': 'Reject once', 'kind': 'reject_once'},
          ],
        },
        'review': {
          'toolCall': {
            'toolCallId': 'call',
            'title': 'diagnostic_ping',
            'rawInput': <String, Object?>{},
          },
          'source': 'sameTurnToolUpdate',
          'reason': 'ready',
          'selectableOptionIds': ['once', 'deny'],
        },
        'submitted': false,
      };
    tester.view.physicalSize = const Size(1024, 900);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    await tester.pumpWidget(
      panel(
        f,
        policy: {...access, 'mode': 'review', 'canReview': true},
        expanded: true,
      ),
    );
    await settle(tester);
    expect(find.text('diagnostic_ping'), findsOneWidget);
    expect(find.textContaining('Details matched to this turn'), findsOneWidget);
    final once = find.widgetWithText(OutlinedButton, 'Allow once (allow_once)');
    final always = find.widgetWithText(
      OutlinedButton,
      'Always allow (allow_always)',
    );
    expect(tester.widget<OutlinedButton>(always).onPressed, isNull);
    expect(tester.widget<OutlinedButton>(once).onPressed, isNotNull);
    await tester.ensureVisible(once);
    await tester.tap(once);
    await settle(tester);
    expect(
      f.requests.where((r) => r.$1 == 'mobile.management.permission').single.$2,
      {
        'managementSessionId': session,
        'generation': generation,
        'turnId': turn,
        'permissionKey': 'dddddddd-dddd-4ddd-8ddd-dddddddddddd',
        'optionId': 'once',
      },
    );
    f.permission!['review'] = {
      'reason': 'toolEvidenceChanged',
      'selectableOptionIds': [],
    };
    await tester.pump(const Duration(seconds: 2));
    await settle(tester);
    expect(tester.widget<OutlinedButton>(once).onPressed, isNull);
    expect(
      find.text('Incomplete or changed review. Cancel this permission.'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
    await disposePanel(tester);
  });
  testWidgets(
    'desktop ACP diagnostic is explicit and uses saved revision only',
    (tester) async {
      final calls = <(String, ManagementJson)>[];
      var savedRevision = 7;
      var adapterAvailable = false;
      var probe = <String, Object?>{
        'status': 'notTested',
        'handshakeVerified': false,
      };
      final client = ManagementAgentClient((method, payload, _) async {
        calls.add((method, payload));
        return switch (method) {
          'managementAgent.sessions' => {'items': []},
          'managementAgent.preferences' => {
            'revision': 7,
            'preferences': {
              'defaultProvider': 'codex',
              'mcpEnabled': true,
              'adapterPaths': <String, Object?>{},
            },
          },
          'managementAgent.providers' => {
            'preferencesRevision': savedRevision,
            'items': [
              {
                'provider': 'codex',
                'available': adapterAvailable,
                'discovery': {
                  'status': adapterAvailable ? 'available' : 'cliOnly',
                  'cliAvailable': true,
                  'adapterPackage': '@agentclientprotocol/codex-acp',
                },
                'probe': probe,
              },
            ],
          },
          'managementAgent.probeProvider' => probe = {
            'status': 'checking',
            'handshakeVerified': false,
          },
          _ => throw StateError('Unexpected request: $method'),
        };
      });
      tester.view.physicalSize = const Size(1024, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Center(
              child: SizedBox(
                width: 900,
                height: 720,
                child: ManagementAgentPanel(
                  client: client,
                  memory: ManagementSessionMemory(),
                  expanded: true,
                  onClose: () {},
                ),
              ),
            ),
          ),
        ),
      );
      await settle(tester);
      await tester.tap(find.byTooltip('Settings'));
      await settle(tester);
      expect(
        calls.where((r) => r.$1 == 'managementAgent.probeProvider'),
        isEmpty,
      );
      final testButton = find.widgetWithText(
        OutlinedButton,
        'Test ACP connection',
      );
      expect(testButton, findsOneWidget);
      expect(
        find.text('CLI found, but its separate ACP adapter is missing.'),
        findsOneWidget,
      );
      expect(
        find.textContaining('@agentclientprotocol/codex-acp'),
        findsOneWidget,
      );
      expect(tester.widget<OutlinedButton>(testButton).onPressed, isNull);
      adapterAvailable = true;
      final refreshAdapter = find.widgetWithText(
        TextButton,
        'Refresh test result',
      );
      await tester.ensureVisible(refreshAdapter);
      await tester.tap(refreshAdapter);
      await settle(tester);
      expect(
        find.text('CLI found, but its separate ACP adapter is missing.'),
        findsNothing,
      );
      expect(tester.widget<OutlinedButton>(testButton).onPressed, isNotNull);
      await tester.ensureVisible(testButton);
      await tester.tap(testButton);
      await settle(tester);
      expect(
        calls.where((r) => r.$1 == 'managementAgent.probeProvider').single.$2,
        {'provider': 'codex', 'expectedRevision': 7},
      );
      expect(find.text('ACP initialize: checking'), findsOneWidget);
      expect(tester.widget<OutlinedButton>(testButton).onPressed, isNull);
      probe = {
        'status': 'initializedWithExitWarning',
        'handshakeVerified': true,
        'shutdownOutcome': 'forced',
        'protocolVersion': 1,
        'loadSession': true,
        'sessionVerified': false,
        'promptVerified': false,
      };
      final path = find.widgetWithText(
        TextField,
        'ACP adapter path (optional)',
      );
      await tester.ensureVisible(path);
      await tester.enterText(path, 'unsaved-adapter-path');
      await tester.pump(const Duration(seconds: 2));
      await settle(tester);
      expect(
        find.text('ACP initialize: initializedWithExitWarning'),
        findsOneWidget,
      );
      expect(find.text('Adapter exit: forced termination'), findsOneWidget);
      expect(find.textContaining('Resume: supported'), findsOneWidget);
      expect(
        tester.widget<TextField>(path).controller!.text,
        'unsaved-adapter-path',
      );
      expect(tester.widget<OutlinedButton>(testButton).onPressed, isNull);
      savedRevision = 8;
      final refresh = find.widgetWithText(TextButton, 'Refresh test result');
      await tester.ensureVisible(refresh);
      await tester.tap(refresh);
      await settle(tester);
      expect(find.text('ACP initialize: notTested'), findsOneWidget);
      expect(tester.widget<OutlinedButton>(testButton).onPressed, isNull);
      expect(
        calls.where((r) => r.$1 == 'managementAgent.probeProvider'),
        hasLength(1),
      );
      expect(
        calls.where(
          (r) => r.$1.endsWith('.prompt') || r.$1.endsWith('.createSession'),
        ),
        isEmpty,
      );
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );
  testWidgets(
    'attention badge baselines old results, deduplicates updates and opens exact session',
    (tester) async {
      final action = 'dddddddd-dddd-4ddd-8ddd-dddddddddddd';
      var snapshot = <String, Object?>{
        'version': 1,
        'pendingCount': 0,
        'pendingSessions': [],
        'results': [
          {
            'managementSessionId': session,
            'actionId': action,
            'status': 'delivered',
            'taskStatus': null,
            'taskSuccessVerified': false,
          },
        ],
      };
      var calls = 0;
      String? selected;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: ManagementAttentionButton(
              load: () async {
                calls++;
                return snapshot;
              },
              onTap: (id) => selected = id,
            ),
          ),
        ),
      );
      await settle(tester);
      expect(tester.widget<Badge>(find.byType(Badge)).isLabelVisible, false);
      snapshot = {
        ...snapshot,
        'results': [
          {
            'managementSessionId': session,
            'actionId': action,
            'status': 'delivered',
            'taskStatus': 'turnEnded',
            'taskSuccessVerified': false,
          },
        ],
      };
      await tester.pump(const Duration(seconds: 3));
      await settle(tester);
      expect(tester.widget<Badge>(find.byType(Badge)).isLabelVisible, true);
      expect(find.text('1'), findsOneWidget);
      await tester.pump(const Duration(seconds: 3));
      await settle(tester);
      expect(find.text('1'), findsOneWidget);
      await tester.tap(find.byType(IconButton));
      await settle(tester);
      expect(selected, session);
      expect(tester.widget<Badge>(find.byType(Badge)).isLabelVisible, false);
      expect(calls, greaterThanOrEqualTo(3));
      await disposePanel(tester);
    },
  );
  test(
    'attention rejects inconsistent counts and never reports old result as new',
    () {
      final tracker = ManagementAttention();
      final result = {
        'managementSessionId': session,
        'actionId': 'dddddddd-dddd-4ddd-8ddd-dddddddddddd',
        'status': 'delivered',
        'taskStatus': null,
        'taskSuccessVerified': false,
      };
      final snapshot = <String, Object?>{
        'version': 1,
        'pendingCount': 2,
        'pendingSessions': [
          {'managementSessionId': session, 'count': 2},
        ],
        'results': [result],
      };
      tracker.update(snapshot);
      expect(tracker.pendingCount, 2);
      expect(tracker.unreadCount, 0);
      expect(
        () => tracker.update({...snapshot, 'pendingCount': 3}),
        throwsFormatException,
      );
      expect(tracker.pendingCount, 2);
      tracker.invalidate(forget: true);
      expect(tracker.target, isNull);
      tracker.update(snapshot);
      expect(tracker.unreadCount, 0);
    },
  );
  testWidgets(
    'receipt archive pages and exact lookup remain scoped and read only',
    (tester) async {
      final f = Fixture()
        ..receiptArchive = true
        ..stopped = true;
      tester.view.physicalSize = const Size(1024, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(panel(f, policy: access, expanded: true));
      await settle(tester);
      final browse = find.text('Browse receipt history');
      expect(browse, findsOneWidget);
      await tester.ensureVisible(browse);
      await tester.tap(browse);
      await settle(tester);
      expect(find.textContaining('Latest receipt'), findsOneWidget);
      final older = find.widgetWithText(TextButton, 'Older');
      await tester.ensureVisible(older);
      await tester.tap(older);
      await settle(tester);
      expect(find.textContaining('Older receipt'), findsOneWidget);
      final pages = f.requests
          .where((r) => r.$1 == 'mobile.management.actionReceipts')
          .toList();
      expect(pages.last.$2, {
        'managementSessionId': session,
        'limit': 16,
        'beforeActionId': 'dddddddd-dddd-4ddd-8ddd-dddddddddddd',
      });
      final field = find.widgetWithText(TextField, 'Action ID');
      await tester.ensureVisible(field);
      await tester.enterText(field, 'dddddddd-dddd-4ddd-8ddd-dddddddddddd');
      await tester.tap(find.byTooltip('Find exact receipt'));
      await settle(tester);
      expect(find.textContaining('Latest receipt'), findsOneWidget);
      expect(
        f.requests
            .where((r) => r.$1 == 'mobile.management.actionReceipts')
            .last
            .$2,
        {
          'managementSessionId': session,
          'limit': 16,
          'actionId': 'dddddddd-dddd-4ddd-8ddd-dddddddddddd',
        },
      );
      expect(find.widgetWithText(FilledButton, 'Approve'), findsNothing);
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );
  testWidgets('delivery and native turn observation remain distinct', (
    tester,
  ) async {
    final f = Fixture()
      ..action = {
        'actionId': 'action',
        'turnId': turn,
        'status': 'delivered',
        'action': {
          'kind': 'agentMessage',
          'text': 'Build it',
          'target': {
            'workspace': {'name': 'Fixture', 'path': 'fixture'},
            'sessionId': 'pty',
            'tabId': 'tab',
            'sessionInstanceId': 42,
            'provider': 'codex',
            'conversationId': 'activation',
            'stateStartedAt': '2026-12-10T09:00:00Z',
          },
        },
      }
      ..savedReceipts = [
        {
          'actionId': 'action',
          'actionKind': 'agentMessage',
          'status': 'delivered',
          'taskStatus': 'turnEnded',
          'reportAvailable': true,
          'taskSuccessVerified': false,
        },
      ];
    tester.view.physicalSize = const Size(1024, 900);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    await tester.pumpWidget(
      panel(
        f,
        policy: {...access, 'mode': 'review', 'canReview': true},
        expanded: true,
      ),
    );
    await settle(tester);
    final summary = find.text('Saved action receipts (1)');
    expect(summary, findsOneWidget);
    await tester.ensureVisible(summary);
    await tester.tap(summary);
    await tester.pumpAndSettle();
    expect(find.text('agentMessage · delivered'), findsOneWidget);
    expect(
      find.textContaining(
        'Matching native turn ended; work success is not verified.',
      ),
      findsOneWidget,
    );
    expect(
      find.textContaining('A bounded Agent report is available'),
      findsOneWidget,
    );
    expect(find.widgetWithText(FilledButton, 'Approve'), findsNothing);
    expect(tester.takeException(), isNull);
    await disposePanel(tester);
  });
  testWidgets(
    'saved uncertain receipt remains visible after Host restart without approval controls',
    (tester) async {
      final f = Fixture()
        ..stopped = true
        ..savedReceipts = [
          {
            'actionKind': 'agentMessage',
            'actionId': 'historical-action',
            'status': 'uncertain',
            'note': 'Inspect before retrying. No replay.',
            'verifyBeforeRetry': true,
            'updatedAt': '2026-12-10T09:00:00Z',
          },
        ];
      tester.view.physicalSize = const Size(1024, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(
        panel(
          f,
          policy: {...access, 'mode': 'review', 'canReview': true},
          expanded: true,
        ),
      );
      await settle(tester);
      final summary = find.text('Saved action receipts (1)');
      expect(summary, findsOneWidget);
      await tester.ensureVisible(summary);
      await tester.tap(summary);
      await tester.pumpAndSettle();
      expect(find.text('agentMessage · uncertain'), findsOneWidget);
      expect(
        find.textContaining('Inspect before retrying. No replay.'),
        findsOneWidget,
      );
      expect(find.widgetWithText(FilledButton, 'Approve'), findsNothing);
      expect(
        f.requests.where((r) => r.$1 == 'mobile.management.actionDecision'),
        isEmpty,
      );
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );
  testWidgets(
    'review renders full Agent instruction and submits exact action identity',
    (tester) async {
      const id = 'dddddddd-dddd-4ddd-8ddd-dddddddddddd';
      const instruction = 'Review this build\nDo not modify unrelated files.';
      final f = Fixture()
        ..action = {
          'actionId': id,
          'turnId': turn,
          'status': 'pendingApproval',
          'expiresInSeconds': 299,
          'action': {
            'kind': 'agentMessage',
            'target': {
              'workspace': {'name': 'Main', 'path': 'fixture/repo'},
              'sessionId': 'target-terminal',
              'tabId': 'target-tab',
              'sessionInstanceId': 42,
              'provider': 'claude',
              'conversationId': 'target-conversation',
              'stateStartedAt': '2026-12-10T09:00:00Z',
            },
            'text': instruction,
          },
        };
      tester.view.physicalSize = const Size(1024, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(
        panel(
          f,
          policy: {...access, 'mode': 'review', 'canReview': true},
          expanded: true,
        ),
      );
      await settle(tester);
      expect(find.text('Review Agent instruction'), findsOneWidget);
      expect(find.text(instruction), findsOneWidget);
      expect(
        find.text(
          'A delivered receipt does not confirm Agent task completion.',
        ),
        findsOneWidget,
      );
      final approve = find.widgetWithText(FilledButton, 'Approve');
      await tester.ensureVisible(approve);
      await tester.tap(approve);
      await settle(tester);
      final decisions = f.requests
          .where((r) => r.$1 == 'mobile.management.actionDecision')
          .toList();
      expect(decisions.single.$2, {
        'managementSessionId': session,
        'generation': generation,
        'turnId': turn,
        'actionId': id,
        'approved': true,
      });
      expect(find.text('queued'), findsOneWidget);
      expect(find.text('Waiting for PTY acknowledgment.'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );
  testWidgets(
    'read-only mobile policy cannot mutate and hides desktop settings',
    (tester) async {
      final f = Fixture();
      await tester.pumpWidget(
        panel(f, policy: {...access, 'mode': 'readOnly', 'canControl': false}),
      );
      await settle(tester);
      expect(find.text('Read-only access'), findsOneWidget);
      expect(find.byTooltip('Settings'), findsNothing);
      expect(find.text('Pending review on the desktop.'), findsOneWidget);
      final send = tester.widget<IconButton>(
        find.byWidgetPredicate(
          (widget) => widget is IconButton && widget.tooltip == 'Send',
        ),
      );
      expect(send.onPressed, isNull);
      final stop = tester.widget<TextButton>(
        find.widgetWithText(TextButton, 'Stop'),
      );
      expect(stop.onPressed, isNull);
      expect(
        f.requests.every(
          (r) => [
            'mobile.management.sessions',
            'mobile.management.sessionStatus',
            'mobile.management.sessionHistory',
          ].contains(r.$1),
        ),
        isTrue,
      );
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );

  testWidgets(
    'control submits exact Session and generation, then keeps memory on close',
    (tester) async {
      final f = Fixture();
      await tester.pumpWidget(panel(f, policy: access));
      await settle(tester);
      await tester.enterText(
        find.byKey(const ValueKey('management-agent-input-$session')),
        'Check settings',
      );
      await tester.tap(find.byTooltip('Send'));
      await settle(tester);
      final prompts = f.requests
          .where((r) => r.$1 == 'mobile.management.prompt')
          .toList();
      expect(prompts.length, 1);
      expect(prompts.single.$2, {
        'managementSessionId': session,
        'generation': generation,
        'text': 'Check settings',
      });
      await tester.enterText(
        find.byKey(const ValueKey('management-agent-input-$session')),
        'unsent draft',
      );
      await disposePanel(tester);
      expect(f.memory.draft(session), 'unsent draft');
      final before = f.requests.length;
      await tester.pumpWidget(panel(f, policy: access, connected: false));
      await settle(tester);
      expect(find.text('unsent draft'), findsOneWidget);
      expect(find.text('Disconnected · cached history only'), findsOneWidget);
      expect(f.requests.length, before);
      await disposePanel(tester);
    },
  );

  testWidgets('320dp compact and expanded tablet layouts are usable', (
    tester,
  ) async {
    final f = Fixture();
    tester.view.physicalSize = const Size(320, 720);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    await tester.pumpWidget(panel(f, policy: access, scale: 1.25));
    await settle(tester);
    expect(find.byTooltip('Search sessions'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await disposePanel(tester);
    tester.view.physicalSize = const Size(1024, 800);
    await tester.pumpWidget(panel(f, policy: access, expanded: true));
    await settle(tester);
    expect(find.text('Sessions'), findsOneWidget);
    expect(find.text('Daily management · 1 pending'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await disposePanel(tester);
  });
}
