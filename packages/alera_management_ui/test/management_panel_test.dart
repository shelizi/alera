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
  final requests = <(String, ManagementJson)>[];
  late final client = ManagementAgentClient.mobile((method, payload, _) async {
    requests.add((method, payload));
    return switch (method) {
      'mobile.management.sessions' => {
        'items': [view()],
      },
      'mobile.management.sessionStatus' => view(),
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
