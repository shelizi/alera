import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

const session = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa';
const generation = 'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb';
const turn = 'cccccccc-cccc-4ccc-8ccc-cccccccccccc';
const secondSession = 'dddddddd-dddd-4ddd-8ddd-dddddddddddd';
const secondGeneration = 'eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee';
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
  List<ManagementJson> configOptions = [];
  bool configChangePending = false;
  String? configChangeError;
  ManagementJson? action;
  List<Object?>? actionRows;
  List<Object?>? permissionRows;
  ManagementJson? permission;
  bool receiptArchive = false;
  List<ManagementJson> savedReceipts = [];
  bool stopped = false;
  String? phaseOverride;
  String? shutdownOutcome;
  String? failureStage;
  bool failList = false;
  bool failHistory = false;
  bool failStatus = false;
  bool includeSavedMessage = false;
  bool wrongLiveIdentity = false;
  bool includeSecondSession = false;
  bool secondStopped = false;
  bool secondArchived = false;
  bool loseNextCreateResponse = false;
  String? titleOverride;
  int? revisionOverride;
  final createdSessions = <String, ManagementJson>{};
  final toolEvents = <ManagementJson>[];
  Completer<ManagementJson>? delayedStatus;
  Completer<void>? delayedEvents;
  ManagementJson Function(ManagementJson)? historyOverride;
  ManagementJson secondView() => {
    'record': {
      ...record(),
      'id': secondSession,
      'title': 'Second conversation',
      'archived': secondArchived,
    },
    'live': {
      ...live(),
      'managementSessionId': secondSession,
      'generation': secondGeneration,
      'pendingApprovals': 0,
      if (secondStopped) 'phase': 'stopped',
    },
    'canResume': true,
    'recoveryRequired': false,
  };
  ManagementJson currentView() {
    final v = view();
    if (titleOverride != null || revisionOverride != null) {
      v['record'] = {
        ...managementJson(v['record']),
        if (titleOverride != null) 'title': titleOverride,
        if (revisionOverride != null) 'revision': revisionOverride,
      };
    }
    final state = managementJson(v['live']);
    state['configOptions'] = configOptions;
    state['configChangePending'] = configChangePending;
    state['configChangeError'] = configChangeError;
    if (action != null) {
      state['actions'] = [action!];
    }
    if (permission != null) {
      state['phase'] = 'running';
      state['turnId'] = turn;
      state['permissions'] = [permission!];
    }
    if (actionRows != null) state['actions'] = actionRows;
    if (permissionRows != null) {
      state['phase'] = 'running';
      state['turnId'] = turn;
      state['permissions'] = permissionRows;
    }
    if (stopped) {
      state['phase'] = 'stopped';
      state.remove('generation');
    }
    if (phaseOverride != null) state['phase'] = phaseOverride;
    if (shutdownOutcome != null) state['shutdownOutcome'] = shutdownOutcome;
    if (failureStage != null) state['failureStage'] = failureStage;
    if (wrongLiveIdentity) state['managementSessionId'] = turn;
    state['latestCursor'] = toolEvents.length;
    v['live'] = state;
    v['recentActionReceipts'] = savedReceipts;
    if (receiptArchive) v['receiptArchiveVersion'] = 1;
    return v;
  }

  final requests = <(String, ManagementJson)>[];
  late final client = ManagementAgentClient.mobile((method, payload, _) async {
    requests.add((method, payload));
    if (method == 'mobile.management.createSession') {
      final id = payload['managementSessionId'] as String;
      final result = createdSessions.putIfAbsent(
        id,
        () => {
          'record': {
            ...record(),
            'id': id,
            'provider': payload['provider'],
            'title': payload['title'],
            'revision': 0,
            'nativeSessionBound': false,
            'launchAttempted': false,
            'mcpEnabled': payload['mcpEnabled'],
          },
          'live': {
            'managementSessionId': id,
            'phase': 'stopped',
            'pendingApprovals': 0,
          },
          'canResume': false,
          'recoveryRequired': false,
        },
      );
      if (loseNextCreateResponse) {
        loseNextCreateResponse = false;
        failList = true;
        throw StateError('Synthetic lost creation response after commit');
      }
      return result;
    }
    if (method == 'mobile.management.updateSession') {
      if (payload['managementSessionId'] != secondSession) {
        throw StateError('Unexpected update target');
      }
      secondArchived = payload['archived'] == true;
      return secondView();
    }
    if (method == 'mobile.management.sessionStatus' &&
        payload['managementSessionId'] == session &&
        delayedStatus != null) {
      final pending = delayedStatus!;
      delayedStatus = null;
      return pending.future;
    }
    if (method == 'mobile.management.events' && delayedEvents != null) {
      final pending = delayedEvents!;
      delayedEvents = null;
      await pending.future;
    }
    if (failList && method == 'mobile.management.sessions' ||
        failHistory && method == 'mobile.management.sessionHistory' ||
        failStatus && method == 'mobile.management.sessionStatus') {
      throw StateError('Synthetic temporary RPC failure');
    }
    if (method == 'mobile.management.sessionHistory' &&
        historyOverride != null) {
      return historyOverride!(payload);
    }
    return switch (method) {
      'mobile.management.sessions' => {
        'items': [
          currentView(),
          if (includeSecondSession &&
              (!secondArchived || payload['includeArchived'] == true))
            secondView(),
          ...createdSessions.values,
        ],
      },
      'mobile.management.sessionStatus' =>
        createdSessions[payload['managementSessionId']] ??
            (payload['managementSessionId'] == secondSession
                ? secondView()
                : currentView()),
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
        'managementSessionId': payload['managementSessionId'],
        'items': [
          if (includeSavedMessage && (payload['afterSequence'] ?? 0) == 0)
            {
              'sequence': 1,
              'generation': generation,
              'cursor': 1,
              'event': {'kind': 'userPrompt', 'text': 'Saved message survives'},
            },
        ],
        'nextBeforeSequence':
            includeSavedMessage && (payload['afterSequence'] ?? 0) == 0
            ? 1
            : null,
        'latestSequence':
            includeSavedMessage && (payload['afterSequence'] ?? 0) == 0
            ? 1
            : null,
        'hasOlder': false,
        'historyPruned': false,
        'nextSequence': includeSavedMessage ? 1 : payload['afterSequence'] ?? 0,
        'hasMore': false,
      },
      'mobile.management.prompt' => {'accepted': true, 'turnId': turn},
      'mobile.management.setConfigOption' => {
        'accepted': configChangePending = true,
      },
      'mobile.management.stop' => {
        'phase': phaseOverride = 'stopping',
        'shutdownOutcome': shutdownOutcome = 'pending',
      },
      'mobile.management.startSession' => {
        'accepted': !(stopped = false),
        'phase': phaseOverride = 'starting',
        'managementSessionId': session,
        'generation': generation,
      },
      'mobile.management.events' => {
        'generation': generation,
        'items': [
          for (
            var i = (payload['afterCursor'] as int? ?? 0);
            i < toolEvents.length;
            i++
          )
            {'cursor': i + 1, 'event': toolEvents[i]},
        ],
        'historyGap': false,
        'firstCursor': 1,
        'nextCursor': toolEvents.length,
        'latestCursor': toolEvents.length,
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
  required ManagementJson? policy,
  ManagementSessionMemory? memory,
  bool connected = true,
  bool expanded = false,
  double? width,
  double scale = 1.0,
  Locale locale = const Locale('en'),
}) => MaterialApp(
  home: ManagementLocaleScope(
    locale: locale,
    child: MediaQuery(
      data: MediaQueryData(
        size: Size(width ?? (expanded ? 900 : 400), expanded ? 720 : 520),
        textScaler: TextScaler.linear(scale),
      ),
      child: Scaffold(
        body: Center(
          child: SizedBox(
            width: width ?? (expanded ? 900 : 400),
            height: expanded ? 720 : 520,
            child: ManagementAgentPanel(
              client: f.client,
              memory: memory ?? f.memory,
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
  ),
);
Future<void> settle(WidgetTester tester) async {
  for (var i = 0; i < 8; i++) {
    await tester.pump(const Duration(milliseconds: 20));
  }
}

/// The button is offered only to a reader who left the newest message.
Future<void> toLatest(WidgetTester tester) async {
  final button = find.byTooltip('Jump to latest message');
  if (button.evaluate().isNotEmpty) await tester.tap(button);
}

/// A phone offers it in the list of conversations.
Future<void> refresh(WidgetTester tester, [String label = 'Refresh']) async {
  final button = find.byTooltip(label);
  if (button.evaluate().isNotEmpty) return tester.tap(button);
  final list = find.byKey(const Key('management-session-selector'));
  await tester.tap(list);
  await tester.pump();
  await tester.tap(button);
  await tester.tap(list);
}

Future<void> disposePanel(WidgetTester tester) async {
  await tester.pumpWidget(const SizedBox.shrink());
  await tester.pump();
}

void main() {
  testWidgets(
    'terminal input review shows exact mode and text without a gray panel',
    (tester) async {
      final f = Fixture()
        ..includeSavedMessage = true
        ..action = {
          'actionId': 'terminal-action',
          'turnId': turn,
          'status': 'pendingApproval',
          'expiresInSeconds': 30,
          'action': {
            'kind': 'terminalInput',
            'mode': 'submit',
            'text': 'pi',
            'target': {
              'workspace': {'name': 'Fixture', 'path': 'fixture'},
              'sessionId': 'pty',
              'tabId': 'tab',
              'sessionInstanceId': 42,
            },
          },
        };
      await tester.pumpWidget(panel(f, policy: null));
      await settle(tester);
      await toLatest(tester);
      await settle(tester);
      expect(find.text('Review Terminal input'), findsOneWidget);
      expect(find.text('Submit with Enter'), findsOneWidget);
      expect(find.text('pi'), findsOneWidget);
      expect(find.byType(ErrorWidget), findsNothing);
      final approve = find.widgetWithText(FilledButton, 'Approve');
      expect(tester.widget<FilledButton>(approve).onPressed, isNotNull);
      await tester.ensureVisible(approve);
      await tester.tap(approve);
      await settle(tester);
      final decision = f.requests
          .where((r) => r.$1.endsWith('.actionDecision'))
          .single
          .$2;
      expect(decision['actionId'], 'terminal-action');
      expect(decision['approved'], true);
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );

  testWidgets(
    'reopening with retained Runtime actions and refreshing malformed rows preserves the conversation',
    (tester) async {
      final f = Fixture()
        ..includeSavedMessage = true
        ..action = {
          'actionId': 'terminal-action',
          'turnId': turn,
          'status': 'applied',
          'action': {
            'kind': 'openTerminal',
            'workspace': {'name': 'Fixture', 'path': 'fixture'},
          },
        };
      await tester.pumpWidget(panel(f, policy: null));
      await settle(tester);
      final input = find.byKey(
        const ValueKey('management-agent-input-$session'),
      );
      await tester.enterText(input, 'Keep the draft');
      await disposePanel(tester);
      // Reopen the UI against the same running Host, not a cleared ledger.
      await tester.pumpWidget(panel(f, policy: null));
      await settle(tester);
      expect(find.byType(ErrorWidget), findsNothing);
      expect(find.text('Keep the draft'), findsOneWidget);
      expect(find.byTooltip('Refresh'), findsOneWidget);
      expect(find.text('Open Terminal'), findsOneWidget);
      f.actionRows = [
        null,
        f.action,
        {'status': 'pendingApproval'},
      ];
      f.permissionRows = [
        null,
        {'key': 17},
      ];
      await refresh(tester);
      await settle(tester);
      expect(tester.takeException(), isNull);
      expect(find.byType(ErrorWidget), findsNothing);
      expect(input, findsOneWidget);
      expect(find.text('Keep the draft'), findsOneWidget);
      expect(find.byTooltip('Refresh'), findsOneWidget);
      expect(find.widgetWithText(FilledButton, 'Approve'), findsNothing);
      // A corrected snapshot replaces only the offending rows.
      f.actionRows = null;
      f.permissionRows = null;
      await refresh(tester);
      await settle(tester);
      expect(tester.takeException(), isNull);
      expect(find.text('Open Terminal'), findsOneWidget);
      expect(find.text('Keep the draft'), findsOneWidget);
      expect(
        find.text('Unsupported action. Update the client before approving.'),
        findsNothing,
      );
      expect(find.byType(ErrorWidget), findsNothing);
      await disposePanel(tester);
      // A newly launched Classic app has a fresh UI cache while the Runtime
      // still has the completed action and durable conversation history.
      await tester.pumpWidget(
        panel(f, policy: null, memory: ManagementSessionMemory()),
      );
      await settle(tester);
      expect(tester.takeException(), isNull);
      expect(find.byType(ErrorWidget), findsNothing);
      expect(find.text('Open Terminal'), findsOneWidget);
      expect(input, findsOneWidget);
      expect(find.byTooltip('Refresh'), findsOneWidget);
      await disposePanel(tester);
    },
  );

  testWidgets(
    'terminal and settings action receipts do not replace the desktop panel with an error',
    (tester) async {
      final f = Fixture()
        ..includeSavedMessage = true
        ..toolEvents.add({
          'kind': 'userPrompt',
          'text': 'Open Terminal and enter pi',
        });
      await tester.pumpWidget(panel(f, policy: null));
      await settle(tester);
      final input = find.byKey(
        const ValueKey('management-agent-input-$session'),
      );
      expect(input, findsOneWidget);
      await tester.enterText(input, 'Keep this draft');
      final workspace = {
        'workspaceId': 'workspace',
        'instanceId': 'instance',
        'projectId': 'project',
        'hostId': 'host',
        'name': 'Fixture',
        'path': 'fixture',
      };
      for (final state in ['applying', 'applied']) {
        f.action = {
          'actionId': 'terminal-action',
          'turnId': turn,
          'status': state,
          'authorizationSource': 'automaticMcp',
          'requiresDesktopApproval': false,
          'action': {'kind': 'openTerminal', 'workspace': workspace},
          'result': {'message': 'Terminal created'},
        };
        await refresh(tester);
        await settle(tester);
        expect(tester.takeException(), isNull);
        expect(find.byType(ErrorWidget), findsNothing);
        expect(find.text('Keep this draft'), findsOneWidget);
        expect(input, findsOneWidget);
        await toLatest(tester);
        await settle(tester);
        expect(find.text('Open Terminal'), findsOneWidget);
        expect(find.text('Fixture · fixture'), findsOneWidget);
      }
      f.action = {
        'actionId': 'settings-action',
        'turnId': turn,
        'status': 'applied',
        'action': {
          'kind': 'settings',
          'changes': [
            {'path': 'editor.tabSize', 'expectedValue': 2, 'value': 4},
          ],
        },
      };
      await refresh(tester);
      await settle(tester);
      await toLatest(tester);
      await settle(tester);
      expect(tester.takeException(), isNull);
      expect(find.byType(ErrorWidget), findsNothing);
      expect(find.text('Review settings changes'), findsOneWidget);
      expect(find.text('Keep this draft'), findsOneWidget);
      expect(find.widgetWithText(FilledButton, 'Approve'), findsNothing);
      await disposePanel(tester);
    },
  );

  testWidgets(
    'desktop compact header merges session and live status while history stays accessible',
    (tester) async {
      final f = Fixture()
        ..toolEvents.addAll([
          {'kind': 'userPrompt', 'text': 'Switch to another tab'},
          {
            'kind': 'promptFinished',
            'stopReason': 'end_turn',
            'elapsedMs': 65000,
          },
        ]);
      await tester.pumpWidget(panel(f, policy: null));
      await settle(tester);
      final selector = find.byKey(const Key('management-session-selector'));
      final phase = find.text('Ready');
      expect(selector, findsOneWidget);
      expect(phase, findsOneWidget);
      expect(
        (tester.getCenter(selector).dy - tester.getCenter(phase).dy).abs(),
        lessThan(8),
      );
      expect(find.byTooltip('New session (default Agent)'), findsOneWidget);
      expect(find.byTooltip('Jump to latest message'), findsNothing);
      expect(find.widgetWithText(TextButton, 'Stop'), findsNothing);
      expect(find.text('Switch to another tab'), findsOneWidget);
      final status = find.text('Worked for 1m 5s');
      expect(status, findsOneWidget);
      expect(find.textContaining('Turn:'), findsNothing);
      await tester.tap(selector);
      await settle(tester);
      expect(find.text('Daily management · 1 pending'), findsOneWidget);
      await tester.tap(selector);
      await settle(tester);
      expect(find.text('Switch to another tab'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(panel(f, policy: null, width: 320));
      await settle(tester);
      expect(find.text('Claude Code · Ready'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(panel(f, policy: null, scale: 1.3));
      await settle(tester);
      expect(find.text('Claude Code · Ready'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );

  testWidgets('Pi Agent is selectable only from the Host provider list', (
    tester,
  ) async {
    final f = Fixture()..stopped = true;
    await tester.pumpWidget(
      panel(
        f,
        policy: {
          ...access,
          'providers': ['claude', 'pi'],
        },
      ),
    );
    await settle(tester);
    await tester.tap(find.byKey(const ValueKey('management-quick-agent')));
    await settle(tester);
    await tester.pump(const Duration(milliseconds: 350));
    final pi = find.byTooltip('New session with Pi Agent');
    expect(pi, findsOneWidget);
    expect(find.byKey(const ValueKey('management-agent-codex')), findsNothing);
    await tester.tap(pi);
    await tester.pumpAndSettle();
    final call = f.requests
        .where((r) => r.$1 == 'mobile.management.createSession')
        .single
        .$2;
    expect(call['provider'], 'pi');
    expect(call['managementSessionId'], isNot(session));
    expect(f.memory.selectedId, call['managementSessionId']);
    expect(f.requests.where((r) => r.$1.endsWith('.prompt')), isEmpty);
    expect(tester.takeException(), isNull);
    await disposePanel(tester);
  });

  testWidgets('a chat opens with whole turns, not inside an answer', (
    tester,
  ) async {
    final f = Fixture();
    ManagementJson row(int sequence) => {
      'sequence': sequence,
      'generation': generation,
      'cursor': sequence,
      'event': sequence == 1
          ? {'kind': 'userPrompt', 'text': 'Explain it'}
          : {
              'kind': 'update',
              'update': {
                'sessionUpdate': 'agent_message_chunk',
                'content': {'type': 'text', 'text': 'word$sequence '},
              },
            },
    };
    f.historyOverride = (payload) {
      final before = payload['beforeSequence'] as int?;
      final after = payload['afterSequence'] as int?;
      final last = (before ?? 201) - 1;
      final first = (last - ((payload['limit'] as int?) ?? 64) + 1).clamp(
        1,
        200,
      );
      final items = after != null
          ? <ManagementJson>[]
          : [for (var i = first; i <= last; i++) row(i)];
      return {
        'managementSessionId': session,
        'items': items,
        'nextBeforeSequence': items.firstOrNull?['sequence'],
        'latestSequence': items.lastOrNull?['sequence'],
        'hasOlder': after == null && first > 1,
        'historyPruned': false,
        'nextSequence': after ?? last,
        'hasMore': false,
      };
    };
    await tester.pumpWidget(panel(f, policy: access));
    await settle(tester);
    final messages = f.memory.cache(session).messages;
    expect(messages.first.text, 'Explain it');
    expect(messages[1].text, startsWith('word2 '));
    expect(f.memory.cache(session).hasOlder, isFalse);
    await disposePanel(tester);
  });

  testWidgets('quick Agent choice and stopped model status remain visible', (
    tester,
  ) async {
    final f = Fixture()..stopped = true;
    await tester.pumpWidget(panel(f, policy: access));
    await settle(tester);
    expect(find.text('Claude Code'), findsWidgets);
    final selector = find.byKey(const ValueKey('management-quick-agent'));
    final input = find.byKey(const ValueKey('management-agent-input-$session'));
    expect(
      tester.getTopLeft(selector).dy,
      greaterThanOrEqualTo(tester.getBottomLeft(input).dy),
    );
    await tester.tap(selector);
    await settle(tester);
    await tester.pump(const Duration(milliseconds: 350));
    expect(find.byType(SimpleDialog), findsNothing);
    expect(find.text('Model: loads when you write'), findsOneWidget);
    final codex = find.byKey(const ValueKey('management-agent-codex'));
    expect(codex, findsOneWidget);
    expect(
      tester.getBottomLeft(codex).dy,
      lessThanOrEqualTo(tester.getTopLeft(selector).dy),
    );
    await tester.tap(codex);
    await tester.pumpAndSettle();
    final call = f.requests
        .where((r) => r.$1 == 'mobile.management.createSession')
        .single
        .$2;
    expect(call['provider'], 'codex');
    expect(call['title'], 'New session');
    expect(call['managementSessionId'], isNot(session));
    expect(f.memory.selectedId, call['managementSessionId']);
    expect(f.requests.where((r) => r.$1.endsWith('.prompt')), isEmpty);
    expect(tester.takeException(), isNull);
    await disposePanel(tester);
  });

  testWidgets(
    'session right-click archives the exact stopped row without switching',
    (tester) async {
      final f = Fixture()
        ..includeSecondSession = true
        ..secondStopped = true;
      tester.view.physicalSize = const Size(1024, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(panel(f, policy: access, expanded: true));
      await settle(tester);
      final row = find.byKey(const ValueKey(secondSession));
      if (row.evaluate().isEmpty) {
        await tester.tap(find.byKey(const Key('management-session-selector')));
        await settle(tester);
      }
      expect(row, findsOneWidget);
      await tester.tap(
        row,
        kind: PointerDeviceKind.mouse,
        buttons: kSecondaryMouseButton,
      );
      await settle(tester);
      await tester.pump(const Duration(milliseconds: 350));
      await tester.tap(find.widgetWithText(PopupMenuItem<String>, 'Archive'));
      await settle(tester);
      expect(
        f.requests
            .where((r) => r.$1 == 'mobile.management.updateSession')
            .single
            .$2['managementSessionId'],
        secondSession,
      );
      expect(f.secondArchived, isTrue);
      expect(f.memory.selectedId, session);
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );

  testWidgets('long press restores an archived session without selecting it', (
    tester,
  ) async {
    final f = Fixture()
      ..includeSecondSession = true
      ..secondStopped = true
      ..secondArchived = true;
    f.memory.includeArchived = true;
    await tester.pumpWidget(panel(f, policy: access));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await tester.pumpAndSettle();
    await tester.longPress(find.byKey(const ValueKey(secondSession)));
    await tester.pumpAndSettle();
    await tester.tap(
      find.widgetWithText(PopupMenuItem<String>, 'Restore archived session'),
    );
    await tester.pumpAndSettle();
    expect(f.secondArchived, isFalse);
    expect(f.memory.selectedId, session);
    expect(tester.takeException(), isNull);
    await disposePanel(tester);
  });

  testWidgets('model selection retains session and draft until host confirms', (
    tester,
  ) async {
    final f = Fixture()
      ..configOptions = [
        {
          'id': 'model',
          'name': 'Model',
          'category': 'model',
          'currentValue': 'a',
          'options': [
            {'value': 'a', 'name': 'Model A'},
            {'value': 'b', 'name': 'Model B'},
          ],
        },
      ];
    await tester.pumpWidget(panel(f, policy: access));
    await settle(tester);
    final input = find.byKey(const ValueKey('management-agent-input-$session'));
    final selector = find.byKey(const ValueKey('management-quick-agent'));
    await tester.enterText(input, 'Continue our discussion');
    await tester.tap(selector);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Model B'));
    await tester.pumpAndSettle();
    final call = f.requests
        .where((r) => r.$1 == 'mobile.management.setConfigOption')
        .single
        .$2;
    expect(call, {
      'managementSessionId': session,
      'generation': generation,
      'configId': 'model',
      'value': 'b',
    });
    expect(find.text('Model A'), findsOneWidget);
    final send = find.byWidgetPredicate(
      (w) => w is IconButton && w.tooltip == 'Send',
    );
    expect(tester.widget<IconButton>(send).onPressed, isNull);
    // The list stays readable, but takes nothing while the change is open.
    await tester.tap(selector);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Model B'));
    await tester.pumpAndSettle();
    expect(
      f.requests.where((r) => r.$1 == 'mobile.management.setConfigOption'),
      hasLength(1),
    );
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();
    f.configOptions[0]['currentValue'] = 'b';
    f.configChangePending = false;
    await refresh(tester);
    await settle(tester);
    expect(find.text('Model B'), findsOneWidget);
    expect(
      tester.widget<TextField>(input).controller!.text,
      'Continue our discussion',
    );
    expect(tester.widget<IconButton>(send).onPressed, isNotNull);
    expect(f.memory.selectedId, session);
    expect(f.requests.where((r) => r.$1.endsWith('.createSession')), isEmpty);
    expect(tester.takeException(), isNull);
    await disposePanel(tester);
  });

  testWidgets(
    'new session without saved default uses available provider without dialog',
    (tester) async {
      final f = Fixture();
      await tester.pumpWidget(
        panel(f, policy: {...access, 'defaultProvider': null}),
      );
      await settle(tester);
      await tester.tap(find.byTooltip('New session (default Agent)'));
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsNothing);
      final call = f.requests
          .where((r) => r.$1 == 'mobile.management.createSession')
          .single
          .$2;
      expect(call['provider'], 'claude');
      expect(call['title'], 'New session');
      expect(f.memory.selectedId, call['managementSessionId']);
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );

  testWidgets(
    'loading variable-height earlier history retains the visible message anchor',
    (tester) async {
      final f = Fixture();
      List<ManagementJson> rows(int first, int last, {bool older = false}) => [
        for (var i = first; i <= last; i++)
          {
            'sequence': i,
            'generation': generation,
            'cursor': i,
            'event': {
              'kind': 'userPrompt',
              'text': older
                  ? 'Older $i\n${List.filled(i % 9 + 3, 'Long historical line').join('\n')}'
                  : 'Retained $i',
            },
          },
      ];
      f.historyOverride = (payload) {
        final before = payload['beforeSequence'];
        final after = payload['afterSequence'];
        final items = before != null
            ? rows(1, 64, older: true)
            : after != null
            ? <ManagementJson>[]
            : rows(65, 128);
        return {
          'managementSessionId': session,
          'items': items,
          'nextBeforeSequence': items.isEmpty ? null : items.first['sequence'],
          'latestSequence': items.isEmpty ? null : items.last['sequence'],
          'hasOlder': before == null && after == null,
          'historyPruned': false,
          'nextSequence': items.isEmpty ? after ?? 0 : items.last['sequence'],
          'hasMore': false,
        };
      };
      // Seed the initial page and a saved reading position, avoiding the
      // intentionally automatic first-open jump to the latest message.
      f.memory.selectedId = session;
      f.memory.cache(session).appendTail(f.historyOverride!({}));
      f.memory
        ..places.setChat(session, (
          message: '$generation:65',
          bottom: 160,
          last: '$generation:128',
          length: 12,
          ended: false,
        ));
      await tester.pumpWidget(panel(f, policy: access));
      await settle(tester);
      final list = find.byKey(const ValueKey('management-history-$session'));
      final retained = find.byKey(
        const ValueKey('history-$session-$generation:65'),
      );
      expect(retained, findsOneWidget);
      expect(tester.getRect(list).overlaps(tester.getRect(retained)), isTrue);
      final y = tester.getTopLeft(retained).dy;
      final controller = tester.widget<CustomScrollView>(list).controller!;
      final offset = controller.position.pixels;
      await tester.tap(find.text('Load earlier messages'));
      await settle(tester);
      expect(f.memory.cache(session).messages.length, 128);
      expect(
        retained,
        findsOneWidget,
        reason: 'Retained message must still be built after variable-height prepend',
      );
      expect(tester.getRect(list).overlaps(tester.getRect(retained)), isTrue);
      expect(tester.getTopLeft(retained).dy, closeTo(y, 1));
      expect(controller.position.pixels, closeTo(offset, 1));
      controller.jumpTo(-180);
      await settle(tester);
      final negativeOffset = controller.position.pixels;
      expect(negativeOffset, lessThan(-100));
      final yLeft = tester.getTopLeft(retained).dy;
      await disposePanel(tester);
      await tester.pumpWidget(panel(f, policy: access));
      await settle(tester);
      expect(tester.getTopLeft(retained).dy, closeTo(yLeft, 1));
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );
  testWidgets(
    'scrolling to earlier messages during a live RPC never jumps back to the latest',
    (tester) async {
      final f = Fixture();
      for (var i = 0; i < 40; i++) {
        f.toolEvents.add({'kind': 'userPrompt', 'text': 'Message $i'});
      }
      await tester.pumpWidget(panel(f, policy: access));
      await settle(tester);
      final list = find.byKey(const ValueKey('management-history-$session'));
      final scroll = tester.widget<CustomScrollView>(list).controller!;
      scroll.jumpTo(scroll.position.maxScrollExtent);
      await settle(tester);
      expect(scroll.position.maxScrollExtent, greaterThan(1000));
      final pending = Completer<void>();
      f.delayedEvents = pending;
      f.toolEvents.add({'kind': 'userPrompt', 'text': 'New incoming message'});
      await refresh(tester);
      await settle(tester);
      expect(f.delayedEvents, isNull);
      await tester.drag(list, const Offset(0, 360));
      await settle(tester);
      final before = scroll.position.pixels;
      expect(scroll.position.extentAfter, greaterThan(100));
      pending.complete();
      await settle(tester);
      expect(scroll.position.pixels, closeTo(before, 80));
      expect(scroll.position.extentAfter, greaterThan(100));
      expect(
        f.memory.cache(session).messages.last.text,
        'New incoming message',
      );
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );
  testWidgets(
    'completed tool group expands and survives locale and live updates',
    (tester) async {
      final f = Fixture();
      ManagementJson call(String id, String name, String status) => {
        'kind': 'update',
        'update': {
          'sessionUpdate': 'tool_call',
          'toolCallId': id,
          'title': name,
          'status': status,
          'rawOutput': 'never show private output',
        },
      };
      f.toolEvents.addAll([
        call('one', 'Read config', 'completed'),
        call('two', 'Read source', 'completed'),
      ]);
      tester.view.physicalSize = const Size(320, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(panel(f, policy: access, scale: 1.25));
      await settle(tester);
      expect(find.text('Used 2 tools'), findsOneWidget);
      expect(find.text('Read config'), findsNothing);
      await tester.tap(find.text('Used 2 tools'));
      await tester.pumpAndSettle();
      expect(find.text('Read config'), findsOneWidget);
      expect(find.text('Read source'), findsOneWidget);
      f.toolEvents.add(call('three', 'Read docs', 'completed'));
      await refresh(tester);
      await settle(tester);
      await tester.pumpWidget(
        panel(f, policy: access, scale: 1.25, locale: const Locale('zh', 'TW')),
      );
      await settle(tester);
      final group = find.text('使用 3 個工具');
      await tester.ensureVisible(group);
      expect(group, findsOneWidget);
      expect(find.text('Read docs'), findsOneWidget);
      await tester.tap(group);
      await tester.pumpAndSettle();
      expect(find.text('Read config'), findsNothing);
      f.toolEvents.addAll([
        call('failed', 'Failed command', 'failed'),
        call('running', 'Running command', 'in_progress'),
      ]);
      await refresh(tester, '重新整理');
      await settle(tester);
      // One quiet row for the whole run, but never a hidden failure.
      expect(find.text('使用 5 個工具'), findsOneWidget);
      expect(find.textContaining('1 個失敗'), findsOneWidget);
      expect(find.text('Failed command'), findsNothing);
      await tester.tap(find.text('使用 5 個工具'));
      await tester.pumpAndSettle();
      expect(find.text('Failed command'), findsOneWidget);
      expect(find.text('Running command'), findsOneWidget);
      expect(find.text('never show private output'), findsNothing);
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );
  testWidgets(
    'verified automatic title refreshes list and search even when list RPC fails',
    (tester) async {
      final f = Fixture()
        ..titleOverride = 'New session'
        ..revisionOverride = 0;
      await tester.pumpWidget(
        panel(f, policy: access, locale: const Locale('zh', 'TW')),
      );
      await settle(tester);
      expect(find.text('新對話'), findsOneWidget);
      final draft = find.byKey(
        const ValueKey('management-agent-input-$session'),
      );
      await tester.enterText(draft, 'Preserved draft');
      await settle(tester);
      f
        ..failList = true
        ..titleOverride = 'Agent title from Host'
        ..revisionOverride = 1;
      await refresh(tester, '重新整理');
      await settle(tester);
      expect(find.text('Agent title from Host'), findsOneWidget);
      expect(
        tester.widget<TextField>(draft).controller!.text,
        'Preserved draft',
      );
      expect(
        managementJson(f.memory.sessionSummaries.single['record'])['title'],
        'Agent title from Host',
      );
      await tester.tap(find.byKey(const Key('management-session-selector')));
      await settle(tester);
      final search = find.byWidgetPredicate(
        (w) => w is TextField && w.decoration?.hintText == '搜尋對話',
      );
      await tester.enterText(search, 'Agent title from Host');
      await settle(tester);
      expect(
        find.descendant(
          of: find.byType(ListTile),
          matching: find.textContaining('Agent title from Host'),
        ),
        findsOneWidget,
      );
      await tester.tap(find.byKey(const Key('management-session-selector')));
      await settle(tester);
      expect(f.memory.selectedId, session);
      expect(
        tester.widget<TextField>(draft).controller!.text,
        'Preserved draft',
      );
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );
  testWidgets(
    'localized optional title sends canonical default and retries the same creation after locale change',
    (tester) async {
      final f = Fixture()..loseNextCreateResponse = true;
      await tester.pumpWidget(
        panel(f, policy: access, locale: const Locale('zh', 'TW')),
      );
      await settle(tester);
      await tester.tap(find.byTooltip('對話選項'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('選擇代理建立對話'));
      await settle(tester);
      await tester.pump(const Duration(milliseconds: 300));
      final dialog = find.byType(AlertDialog);
      final title = find.descendant(
        of: dialog,
        matching: find.byType(TextField),
      );
      expect(tester.widget<TextField>(title).controller!.text, isEmpty);
      expect(tester.widget<TextField>(title).decoration!.hintText, '新對話');
      expect(find.text('留空由 Agent 自動命名。'), findsOneWidget);
      await tester.tap(find.widgetWithText(FilledButton, '建立'));
      await tester.pumpAndSettle();
      final first = f.requests
          .where((r) => r.$1 == 'mobile.management.createSession')
          .single
          .$2;
      expect(first['title'], 'New session');
      expect(first['provider'], 'claude');
      expect(first['mcpEnabled'], true);
      expect(f.createdSessions.length, 1);
      expect(f.memory.pendingCreate!['id'], first['managementSessionId']);
      await tester.pumpWidget(
        panel(f, policy: access, locale: const Locale('ja')),
      );
      await settle(tester);
      f.failList = false;
      await tester.tap(find.byTooltip('セッション作成を再試行'));
      await tester.pumpAndSettle();
      final calls = f.requests
          .where((r) => r.$1 == 'mobile.management.createSession')
          .toList();
      expect(calls.length, 2);
      expect(calls.last.$2, first);
      expect(f.createdSessions.length, 1);
      expect(f.memory.pendingCreate, isNull);
      expect(f.memory.selectedId, first['managementSessionId']);
      expect(find.text('新規セッション'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );
  testWidgets(
    'localized create title validates UTF-8 bytes and preserves exact manual text',
    (tester) async {
      final f = Fixture();
      await tester.pumpWidget(
        panel(f, policy: access, locale: const Locale('zh', 'CN')),
      );
      await settle(tester);
      await tester.tap(find.byTooltip('会话选项'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('选择代理创建会话'));
      await settle(tester);
      await tester.pump(const Duration(milliseconds: 300));
      final title = find.descendant(
        of: find.byType(AlertDialog),
        matching: find.byType(TextField),
      );
      final create = find.widgetWithText(FilledButton, '创建');
      await tester.enterText(title, List.filled(65, '😀').join());
      await settle(tester);
      expect(tester.widget<FilledButton>(create).onPressed, isNull);
      expect(find.text('标题不得超过 256 个 UTF-8 字节，且不得包含控制字符。'), findsOneWidget);
      const custom = '自訂 {count} 😀';
      await tester.enterText(title, custom);
      await settle(tester);
      await tester.tap(create);
      await tester.pumpAndSettle();
      final request = f.requests
          .where((r) => r.$1 == 'mobile.management.createSession')
          .single
          .$2;
      expect(request['title'], custom);
      expect(f.memory.selectedId, request['managementSessionId']);
      await tester.pumpWidget(
        panel(f, policy: access, locale: const Locale('en')),
      );
      await settle(tester);
      expect(find.text(custom), findsOneWidget);
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );
  testWidgets(
    'compact translated tool cards and session search survive narrow layout and locale changes',
    (tester) async {
      final f = Fixture()..includeSecondSession = true;
      f.toolEvents.addAll([
        {
          'kind': 'update',
          'update': {
            'sessionUpdate': 'tool_call',
            'toolCallId': 'localized-call',
            'title': 'Inspect configuration',
            'kind': 'read',
            'status': 'pending',
          },
        },
        {
          'kind': 'update',
          'update': {
            'sessionUpdate': 'tool_call_update',
            'toolCallId': 'localized-call',
            'status': 'completed',
            'content': [
              {
                'type': 'content',
                'content': {'type': 'text', 'text': 'private result'},
              },
              {'type': 'diff', 'path': 'private file'},
            ],
          },
        },
      ]);
      tester.view.physicalSize = const Size(320, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(
        panel(f, policy: access, locale: const Locale('zh', 'TW'), scale: 1.25),
      );
      await settle(tester);
      await tester.tap(find.text('Inspect configuration'));
      await tester.pumpAndSettle();
      for (final (locale, history, result, searchHint, noMatch) in [
        (const Locale('zh', 'TW'), '回報狀態歷程', '最近回報結果', '搜尋對話', '沒有符合的對話'),
        (const Locale('zh', 'CN'), '报告状态历史', '最近报告结果', '搜索会话', '没有匹配的会话'),
        (
          const Locale('ja'),
          '報告された状態履歴',
          '最新の報告結果',
          'セッションを検索',
          '一致するセッションがありません',
        ),
        (
          const Locale('en'),
          'Reported status history',
          'Latest reported result',
          'Search sessions',
          'No matching sessions',
        ),
      ]) {
        await tester.pumpWidget(
          panel(f, policy: access, locale: locale, scale: 1.25),
        );
        await settle(tester);
        final card = find.text('Inspect configuration').first;
        await tester.ensureVisible(card);
        if (find.text(history).evaluate().isEmpty) {
          await tester.tap(find.text('Inspect configuration').first);
          await tester.pumpAndSettle();
        }
        expect(find.text(history), findsOneWidget);
        expect(find.text(result), findsOneWidget);
        expect(find.text('private result'), findsNothing);
        expect(find.text('private file'), findsNothing);
        expect(tester.takeException(), isNull);
        await tester.tap(find.byKey(const Key('management-session-selector')));
        await settle(tester);
        final search = find.byWidgetPredicate(
          (w) => w is TextField && w.decoration?.hintText == searchHint,
        );
        expect(search, findsOneWidget);
        await tester.enterText(search, 'no-matching-session');
        await settle(tester);
        expect(find.text(noMatch), findsOneWidget);
        await tester.enterText(search, '');
        await settle(tester);
        await tester.tap(find.byKey(const Key('management-session-selector')));
        await settle(tester);
        expect(f.memory.selectedId, session);
        expect(tester.takeException(), isNull);
      }
      await disposePanel(tester);
    },
  );
  testWidgets(
    'all management languages preserve draft, identity and raw messages on live locale change',
    (tester) async {
      final f = Fixture();
      f.toolEvents.addAll([
        {'kind': 'userPrompt', 'text': 'Save'},
        {
          'kind': 'update',
          'update': {
            'sessionUpdate': 'tool_call',
            'toolCallId': 'call-translation',
            'title': 'Read project files',
            'status': 'in_progress',
          },
        },
      ]);
      final input = find.byKey(
        const ValueKey('management-agent-input-$session'),
      );
      await tester.pumpWidget(panel(f, policy: access));
      await settle(tester);
      await tester.enterText(input, 'Draft {count} 中文');
      await settle(tester);
      for (final (locale, title, hint, tool, copy) in [
        (const Locale('zh', 'TW'), '管理代理', '問任何問題，輸入 / 使用指令', '執行中', '複製訊息'),
        (const Locale('zh', 'CN'), '管理代理', '问任何问题，输入 / 使用命令', '运行中', '复制消息'),
        (
          const Locale('ja'),
          '管理エージェント',
          '何でも聞いてください（/ でコマンド）',
          '実行中',
          'メッセージをコピー',
        ),
        (
          const Locale('en'),
          'Management Agent',
          'Ask anything, / for commands',
          'Running',
          'Copy message',
        ),
      ]) {
        await tester.pumpWidget(panel(f, policy: access, locale: locale));
        await settle(tester);
        // Only a wide screen names the panel.
        expect(find.text(title), findsNothing);
        expect(find.text('Daily management'), findsOneWidget);
        expect(find.text('Read project files'), findsOneWidget);
        expect(find.text(tool), findsOneWidget);
        expect(find.text('Save'), findsOneWidget);
        expect(tester.widget<TextField>(input).decoration?.hintText, hint);
        expect(
          tester.widget<TextField>(input).controller!.text,
          'Draft {count} 中文',
        );
        expect(find.byTooltip(copy), findsOneWidget);
        expect(f.memory.selectedId, session);
        expect(f.memory.cache(session).messages.first.text, 'Save');
        await tester.pumpWidget(
          panel(f, policy: access, locale: locale, width: 700),
        );
        await settle(tester);
        expect(find.text(title), findsOneWidget);
        expect(tester.takeException(), isNull);
      }
      await disposePanel(tester);
    },
  );
  testWidgets('Agent Markdown and copy actions work in narrow conversation', (
    tester,
  ) async {
    final f = Fixture();
    const source =
        '# Result\n\n**Success** and `code`\n\n~~~sh\nprintf test\n~~~';
    f.toolEvents.add({
      'kind': 'update',
      'update': {
        'sessionUpdate': 'agent_message_chunk',
        'content': {'type': 'text', 'text': source},
      },
    });
    final copied = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData')
          copied.add((call.arguments as Map)['text'] as String);
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    tester.view.physicalSize = const Size(320, 720);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    await tester.pumpWidget(panel(f, policy: access, scale: 1.25));
    await settle(tester);
    expect(find.text('Result'), findsOneWidget);
    expect(find.text('sh'), findsOneWidget);
    await tester.ensureVisible(find.byTooltip('Copy code'));
    await tester.pump();
    await tester.tap(find.byTooltip('Copy code'));
    await settle(tester);
    expect(copied.single.trimRight(), 'printf test');
    final history = tester.widget<CustomScrollView>(
      find.byKey(const ValueKey('management-history-$session')),
    );
    history.controller!.jumpTo(0);
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.byTooltip('Copy message'));
    await tester.pump();
    await tester.tap(find.byTooltip('Copy message'));
    await settle(tester);
    expect(copied.last, source);
    expect(tester.takeException(), isNull);
    await disposePanel(tester);
  });
  testWidgets('session search matches titles, provider and exact identity', (
    tester,
  ) async {
    final f = Fixture()..includeSecondSession = true;
    await tester.pumpWidget(panel(f, policy: access));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await settle(tester);
    final search = find.byWidgetPredicate(
      (w) => w is TextField && w.decoration?.hintText == 'Search sessions',
    );
    expect(find.text('2 sessions'), findsOneWidget);
    await tester.enterText(search, 'second conversation');
    await settle(tester);
    expect(find.text('1 of 2 sessions'), findsOneWidget);
    expect(find.text('Second conversation'), findsOneWidget);
    await tester.enterText(search, 'claude');
    await settle(tester);
    expect(find.text('2 of 2 sessions'), findsOneWidget);
    await tester.enterText(search, secondSession);
    await settle(tester);
    expect(find.text('1 of 2 sessions'), findsOneWidget);
    await tester.enterText(search, 'no matching session');
    await settle(tester);
    expect(find.text('No matching sessions'), findsOneWidget);
    await tester.tap(find.byTooltip('Clear search'));
    await settle(tester);
    expect(find.text('2 sessions'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await disposePanel(tester);
  });
  testWidgets('jump to latest keeps the current conversation and draft', (
    tester,
  ) async {
    final f = Fixture();
    f.toolEvents.addAll([
      for (var i = 0; i < 32; i++)
        {'kind': 'userPrompt', 'text': 'History message $i'},
    ]);
    await tester.pumpWidget(panel(f, policy: access));
    await settle(tester);
    final list = find.byKey(const ValueKey('management-history-$session'));
    final controller = tester.widget<CustomScrollView>(list).controller!;
    expect(controller.position.maxScrollExtent, greaterThan(0));
    controller.jumpTo(0);
    await settle(tester);
    await tester.enterText(
      find.byKey(const ValueKey('management-agent-input-$session')),
      'Retained draft',
    );
    await tester.tap(find.byTooltip('Jump to latest message'));
    await settle(tester);
    expect(controller.position.extentAfter, lessThan(2));
    expect(f.memory.draft(session), 'Retained draft');
    expect(tester.takeException(), isNull);
    await disposePanel(tester);
  });
  testWidgets(
    'tool cards merge live status updates and isolate reused call IDs',
    (tester) async {
      ManagementJson tool(String type, String status, {String? title}) => {
        'kind': 'update',
        'update': {
          'sessionUpdate': type,
          'toolCallId': 'call-1',
          'status': status,
          if (title != null) 'title': title,
          'kind': 'read',
          if (status == 'completed')
            'content': [
              {
                'type': 'content',
                'content': {
                  'type': 'text',
                  'text': 'never display secret result',
                },
              },
              {'type': 'diff', 'path': 'never display private path'},
            ],
          'rawInput': {'secret': 'never display secret input'},
          'rawOutput': 'never display raw output',
        },
      };
      final f = Fixture();
      f.toolEvents.addAll([
        {'kind': 'userPrompt', 'text': 'Inspect project'},
        tool('tool_call', 'pending', title: 'Read project files'),
        tool('tool_call_update', 'in_progress'),
      ]);
      tester.view.physicalSize = const Size(320, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(panel(f, policy: access, scale: 1.25));
      await settle(tester);
      expect(find.text('Read project files'), findsOneWidget);
      expect(find.text('Running'), findsOneWidget);
      expect(find.text('Reported status history'), findsNothing);
      await tester.tap(find.text('Read project files'));
      await tester.pumpAndSettle();
      expect(find.text('Reported status history'), findsOneWidget);
      expect(find.text('Running · 2 events'), findsOneWidget);
      expect(find.text('• Queued'), findsOneWidget);
      expect(find.text('• Running'), findsOneWidget);
      f.toolEvents.add(tool('tool_call_update', 'completed'));
      await refresh(tester);
      await settle(tester);
      expect(find.text('Completed · 3 events'), findsOneWidget);
      expect(find.text('• Completed'), findsOneWidget);
      expect(find.text('Tool type: read'), findsOneWidget);
      expect(find.text('Latest reported result'), findsOneWidget);
      expect(find.text('text: 1'), findsOneWidget);
      expect(find.text('diff: 1'), findsOneWidget);
      expect(find.text('never display secret result'), findsNothing);
      expect(find.text('never display private path'), findsNothing);
      expect(find.text('never display secret input'), findsNothing);
      expect(find.text('never display raw output'), findsNothing);
      final cache = f.memory.cache(session);
      expect(cache.messages.where((m) => m.tool != null).length, 1);
      final key = cache.messages.firstWhere((m) => m.tool != null).tool!.key;
      f.toolEvents.addAll([
        {'kind': 'userPrompt', 'text': 'Next turn'},
        tool('tool_call', 'failed', title: 'Second call'),
      ]);
      await refresh(tester);
      await settle(tester);
      final cards = cache.messages.where((m) => m.tool != null).toList();
      expect(cards.length, 2);
      expect(cards[0].tool!.key, key);
      expect(cards[0].tool!.status, 'completed');
      expect(cards[0].tool!.resultSummary, {
        'text': 1,
        'diff': 1,
        'terminal': 0,
        'other': 0,
      });
      expect(cards[0].tool!.rawOutputReported, isTrue);
      expect(cards[1].tool!.status, 'failed');
      expect(cards[1].tool!.key, isNot(key));
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );
  testWidgets(
    'history and list failures preserve verified status, draft and chat',
    (tester) async {
      final f = Fixture()..includeSavedMessage = true;
      await tester.pumpWidget(panel(f, policy: access));
      await settle(tester);
      final input = find.byKey(
        const ValueKey('management-agent-input-$session'),
      );
      final send = find.byWidgetPredicate(
        (widget) => widget is IconButton && widget.tooltip == 'Send',
      );
      await tester.enterText(input, 'Keep this draft');
      await settle(tester);
      expect(find.text('Saved message survives'), findsOneWidget);
      f.failHistory = true;
      await refresh(tester);
      await settle(tester);
      expect(find.textContaining('History sync interrupted'), findsOneWidget);
      expect(find.text('Saved message survives'), findsOneWidget);
      expect(tester.widget<IconButton>(send).onPressed, isNotNull);
      expect(
        tester.widget<TextField>(input).controller!.text,
        'Keep this draft',
      );
      f.failHistory = false;
      f.failList = true;
      await tester.pump(const Duration(seconds: 2));
      await settle(tester);
      // Force a list refresh without depending on real wall clock time.
      await refresh(tester);
      await settle(tester);
      expect(
        find.textContaining('Session list sync interrupted'),
        findsOneWidget,
      );
      expect(tester.widget<IconButton>(send).onPressed, isNotNull);
      f.failList = false;
      await tester.pump(const Duration(seconds: 2));
      await settle(tester);
      expect(find.textContaining('sync interrupted'), findsNothing);
      expect(find.text('Saved message survives'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );
  testWidgets(
    'status failure and wrong generation identity fail closed and recover',
    (tester) async {
      final f = Fixture()..includeSavedMessage = true;
      await tester.pumpWidget(panel(f, policy: access));
      await settle(tester);
      final input = find.byKey(
        const ValueKey('management-agent-input-$session'),
      );
      final send = find.byWidgetPredicate(
        (widget) => widget is IconButton && widget.tooltip == 'Send',
      );
      await tester.enterText(input, 'Unsaved draft');
      f.failStatus = true;
      await refresh(tester);
      await settle(tester);
      expect(
        find.textContaining('Cached history is read-only'),
        findsOneWidget,
      );
      expect(tester.widget<IconButton>(send).onPressed, isNull);
      expect(find.text('Saved message survives'), findsOneWidget);
      f.failStatus = false;
      f.wrongLiveIdentity = true;
      await tester.pump(const Duration(seconds: 2));
      await settle(tester);
      expect(tester.widget<IconButton>(send).onPressed, isNull);
      f.wrongLiveIdentity = false;
      await tester.pump(const Duration(seconds: 2));
      await settle(tester);
      expect(tester.widget<IconButton>(send).onPressed, isNotNull);
      expect(tester.widget<TextField>(input).controller!.text, 'Unsaved draft');
      expect(find.text('Saved message survives'), findsOneWidget);
      expect(find.textContaining('Cached history is read-only'), findsNothing);
      await tester.pumpWidget(panel(f, policy: access, connected: false));
      await settle(tester);
      expect(tester.widget<IconButton>(send).onPressed, isNull);
      expect(find.text('Saved message survives'), findsOneWidget);
      await tester.pumpWidget(panel(f, policy: access));
      await settle(tester);
      expect(tester.widget<IconButton>(send).onPressed, isNotNull);
      expect(tester.widget<TextField>(input).controller!.text, 'Unsaved draft');
      expect(
        f.requests.where((r) => r.$1 == 'mobile.management.prompt'),
        isEmpty,
      );
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );
  testWidgets(
    'late failure from a previous session cannot disable the current conversation',
    (tester) async {
      final f = Fixture()..includeSecondSession = true;
      await tester.pumpWidget(panel(f, policy: access));
      await settle(tester);
      await tester.enterText(
        find.byKey(const ValueKey('management-agent-input-$session')),
        'First draft',
      );
      final oldStatus = Completer<ManagementJson>();
      f.delayedStatus = oldStatus;
      await refresh(tester);
      await settle(tester);
      expect(f.delayedStatus, isNull);
      await tester.tap(find.byKey(const Key('management-session-selector')));
      await settle(tester);
      await tester.tap(find.text('Second conversation'));
      await settle(tester);
      oldStatus.completeError(StateError('late failure from previous session'));
      await settle(tester);
      final input = find.byKey(
        const ValueKey('management-agent-input-$secondSession'),
      );
      await tester.enterText(input, 'Second draft');
      await tester.pump();
      final send = find.byWidgetPredicate(
        (widget) => widget is IconButton && widget.tooltip == 'Send',
      );
      expect(tester.widget<IconButton>(send).onPressed, isNotNull);
      expect(
        find.textContaining('Could not refresh Management Agent'),
        findsNothing,
      );
      await tester.tap(send);
      await settle(tester);
      final prompt = f.requests
          .where((r) => r.$1 == 'mobile.management.prompt')
          .single
          .$2;
      expect(prompt['managementSessionId'], secondSession);
      expect(prompt['generation'], secondGeneration);
      expect(f.memory.draft(session), 'First draft');
      expect(tester.takeException(), isNull);
      await disposePanel(tester);
    },
  );
  testWidgets(
    'twelve reconnect and resize cycles retain the transcript and draft',
    (tester) async {
      final f = Fixture()..includeSavedMessage = true;
      tester.view.physicalSize = const Size(1024, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(panel(f, policy: access));
      await settle(tester);
      final input = find.byKey(
        const ValueKey('management-agent-input-$session'),
      );
      final send = find.byWidgetPredicate(
        (widget) => widget is IconButton && widget.tooltip == 'Send',
      );
      await tester.enterText(input, 'Retained draft');
      for (var i = 0; i < 12; i++) {
        await tester.pumpWidget(
          panel(f, policy: access, connected: false, expanded: i.isEven),
        );
        await settle(tester);
        expect(tester.widget<IconButton>(send).onPressed, isNull);
        expect(find.text('Saved message survives'), findsOneWidget);
        await tester.pumpWidget(panel(f, policy: access, expanded: i.isOdd));
        await settle(tester);
        expect(tester.widget<IconButton>(send).onPressed, isNotNull);
        expect(
          tester.widget<TextField>(input).controller!.text,
          'Retained draft',
        );
        expect(find.text('Saved message survives'), findsOneWidget);
        expect(tester.takeException(), isNull);
      }
      expect(
        f.requests.where((r) => r.$1 == 'mobile.management.prompt'),
        isEmpty,
      );
      await disposePanel(tester);
    },
  );
  testWidgets(
    'an Agent closed by the Host reopens the original chat on focus',
    (tester) async {
      final f = Fixture();
      tester.view.physicalSize = const Size(1024, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(panel(f, policy: access, expanded: true));
      await settle(tester);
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
      for (final label in ['Start', 'Stop', 'Resume']) {
        expect(find.text(label), findsNothing);
      }
      expect(
        f.requests.where((r) => r.$1 == 'mobile.management.startSession'),
        isEmpty,
      );
      await tester.tap(
        find.byKey(const ValueKey('management-agent-input-$session')),
      );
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
    },
  );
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
    final resume = find.widgetWithText(FilledButton, 'Try Again');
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
  testWidgets('Devin preserves each same-kind permission scope', (
    tester,
  ) async {
    final ids = [for (var i = 1; i <= 5; i++) 'scope-$i'];
    final f = Fixture()
      ..permission = {
        'key': 'dddddddd-dddd-4ddd-8ddd-dddddddddddd',
        'params': {
          'toolCall': {'toolCallId': 'call'},
          'options': [
            for (final id in ids)
              {'optionId': id, 'name': id, 'kind': 'allow_always'},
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
          'selectableOptionIds': ids,
        },
        'submitted': false,
      };
    await tester.pumpWidget(
      panel(
        f,
        policy: {...access, 'mode': 'review', 'canReview': true},
        expanded: true,
      ),
    );
    await settle(tester);
    for (final id in ids) {
      final button = find.ancestor(
        of: find.text('$id (allow_always)'),
        matching: find.bySubtype<ButtonStyleButton>(),
      );
      expect(tester.widget<ButtonStyleButton>(button).onPressed, isNotNull);
    }
    final last = find.widgetWithText(OutlinedButton, 'scope-5 (allow_always)');
    await tester.ensureVisible(last);
    await tester.tap(last);
    await settle(tester);
    final reply = f.requests
        .where((r) => r.$1 == 'mobile.management.permission')
        .single;
    expect(reply.$2['optionId'], 'scope-5');
    expect(tester.takeException(), isNull);
    await disposePanel(tester);
  });

  testWidgets('correlated permission allows all exact native decisions', (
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
            {
              'optionId': 'never',
              'name': 'Reject always',
              'kind': 'reject_always',
            },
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
          'selectableOptionIds': ['once', 'always', 'deny', 'never'],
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
    final once = find.widgetWithText(FilledButton, 'Allow once');
    final always = find.widgetWithText(OutlinedButton, 'Always allow');
    expect(tester.widget<OutlinedButton>(always).onPressed, isNotNull);
    expect(
      tester
          .widget<OutlinedButton>(
            find.widgetWithText(OutlinedButton, 'Reject always'),
          )
          .onPressed,
      isNotNull,
    );
    expect(tester.widget<FilledButton>(once).onPressed, isNotNull);
    await tester.ensureVisible(always);
    await tester.tap(always);
    await settle(tester);
    expect(
      f.requests.where((r) => r.$1 == 'mobile.management.permission').single.$2,
      {
        'managementSessionId': session,
        'generation': generation,
        'turnId': turn,
        'permissionKey': 'dddddddd-dddd-4ddd-8ddd-dddddddddddd',
        'optionId': 'always',
      },
    );
    // A new answer, as from the wire: the one on screen is not written to.
    f.permission = {
      ...f.permission!,
      'review': {'reason': 'toolEvidenceChanged', 'selectableOptionIds': []},
    };
    await tester.pump(const Duration(seconds: 2));
    await settle(tester);
    expect(tester.widget<FilledButton>(once).onPressed, isNull);
    expect(
      find.text(
        'The details changed or do not match, so allowing is off. Reject or cancel, then ask the Agent to try again.',
      ),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
    await disposePanel(tester);
  });
  testWidgets('Pi setup explains SDK and login without probing or installing', (
    tester,
  ) async {
    final calls = <String>[];
    final client = ManagementAgentClient((method, payload, _) async {
      calls.add(method);
      return switch (method) {
        'managementAgent.sessions' => {'items': []},
        'managementAgent.preferences' => {
          'revision': 1,
          'preferences': {
            'defaultProvider': 'pi',
            'mcpEnabled': true,
            'adapterPaths': <String, Object?>{},
          },
        },
        'managementAgent.providers' => {
          'preferencesRevision': 1,
          'items': [
            {
              'provider': 'pi',
              'available': false,
              'discovery': {
                'status': 'adapterMissing',
                'cliAvailable': false,
                'adapterPackage': '@openma/pi-acp',
              },
              'probe': {'status': 'notTested', 'handshakeVerified': false},
            },
          ],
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
      find.textContaining('@earendil-works/pi-coding-agent'),
      findsOneWidget,
    );
    expect(find.textContaining('sign in with Pi'), findsOneWidget);
    final testButton = find.widgetWithText(
      OutlinedButton,
      'Test ACP connection',
    );
    expect(tester.widget<OutlinedButton>(testButton).onPressed, isNull);
    expect(calls.where((m) => m == 'managementAgent.probeProvider'), isEmpty);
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
                'connection': adapterAvailable ? 'native' : null,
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
      expect(
        find.text('Connected directly to the installed program.'),
        findsOneWidget,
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
        'signIn': 'subscription',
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
      expect(find.text('Signed in with a subscription.'), findsOneWidget);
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
      expect(find.text('Browse receipt history'), findsNothing);
      expect(find.text('Operation history'), findsNothing);
      expect(
        f.requests.where((r) => r.$1.endsWith('.actionReceipts')),
        isEmpty,
      );
      await tester.tap(find.byTooltip('Session options'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Operation history'));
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
      await tester.tap(find.byTooltip('Back to conversation'));
      await settle(tester);
      expect(find.textContaining('Latest receipt'), findsNothing);
      expect(find.text('Browse receipt history'), findsNothing);
      expect(
        find.byKey(const ValueKey('management-agent-input-$session')),
        findsOneWidget,
      );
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
      await tester.pump();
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
      // Said once, by the composer.
      expect(
        find.byKey(const Key('management-offline-send-note')),
        findsOneWidget,
      );
      expect(find.text('Disconnected · cached history only'), findsNothing);
      expect(f.requests.length, before);
      await disposePanel(tester);
    },
  );

  testWidgets('sending a stopped session starts the exact generation once', (
    tester,
  ) async {
    final f = Fixture()..stopped = true;
    await tester.pumpWidget(panel(f, policy: access));
    await settle(tester);
    await tester.enterText(
      find.byKey(const ValueKey('management-agent-input-$session')),
      'Start automatically',
    );
    await tester.pump();
    // The simulated Host returns the exact start generation; its subsequent
    // status is not ready until the Agent finishes starting.
    await tester.tap(find.byTooltip('Send'));
    await tester.pump();
    expect(
      f.requests.where((r) => r.$1 == 'mobile.management.startSession').length,
      1,
    );
    expect(
      f.requests.where((r) => r.$1 == 'mobile.management.prompt'),
      isEmpty,
    );
    f.phaseOverride = 'ready';
    await tester.pump(const Duration(milliseconds: 500));
    await settle(tester);
    final prompts = f.requests
        .where((r) => r.$1 == 'mobile.management.prompt')
        .toList();
    expect(prompts.length, 1);
    expect(prompts.single.$2, {
      'managementSessionId': session,
      'generation': generation,
      'text': 'Start automatically',
    });
    expect(tester.takeException(), isNull);
    await disposePanel(tester);
  });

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
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await settle(tester);
    expect(find.text('Daily management · 1 pending'), findsOneWidget);
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await settle(tester);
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
