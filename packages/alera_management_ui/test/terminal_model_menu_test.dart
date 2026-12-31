import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

TerminalModelMenuState _claudeState({
  String? currentModel = 'sonnet',
  String? currentEffort = 'medium',
  TerminalModelPending? pending,
  TerminalModelResult? lastResult,
  bool modelsWarming = false,
}) => TerminalModelMenuState(
  workspaceId: 'ws',
  tabId: 'tab',
  sessionId: 'sess',
  sessionInstanceId: 1,
  agentType: 'claude',
  agentName: 'Claude Code',
  currentModel: currentModel,
  currentEffort: currentEffort,
  currentSource: currentModel == null ? 'unknown' : 'transcript',
  supportsModel: true,
  supportsEffort: true,
  method: 'slashCommand',
  persistsDefaults: true,
  readsBack: true,
  models: const [
    TerminalModelChoice(id: 'sonnet', name: 'Sonnet'),
    TerminalModelChoice(id: 'opus', name: 'Opus'),
  ],
  efforts: const ['low', 'medium', 'high', 'max'],
  modelsWarming: modelsWarming,
  pending: pending,
  lastResult: lastResult,
);

void main() {
  test('TerminalModelMenuState.fromJson parses full payload and chipLabel', () {
    final parsed = TerminalModelMenuState.fromJson({
      'workspaceId': 'ws-1',
      'tabId': 'tab-1',
      'sessionId': 'sess-1',
      'sessionInstanceId': 7,
      'agentType': 'codex',
      'agentName': 'Codex',
      'current': {'model': 'gpt-5.2', 'effort': 'high', 'source': 'transcript'},
      'supported': {
        'model': true,
        'effort': true,
        'method': 'pickerMenu',
        'persistsDefaults': true,
        'readsBack': true,
      },
      'available': {
        'models': [
          {
            'id': 'gpt-5.2',
            'name': 'GPT-5.2',
            'efforts': ['medium', 'high'],
          },
        ],
        'efforts': ['low', 'medium', 'high'],
        'complete': true,
        'warming': false,
      },
      'pending': {
        'status': 'queued',
        'model': 'gpt-5.2',
        'effort': 'medium',
        'waitReason': 'inputNotEmpty',
      },
      'lastResult': {
        'status': 'confirmed',
        'model': 'gpt-5.2',
        'effort': 'high',
      },
    });
    expect(parsed.chipLabel, 'gpt-5.2 · high');
    expect(parsed.persistsDefaults, isTrue);
    expect(parsed.modelsComplete, isTrue);
    expect(parsed.modelsWarming, isFalse);
    expect(parsed.effortsForModel('gpt-5.2'), ['medium', 'high']);
    expect(parsed.pending?.waitReason, 'inputNotEmpty');
    expect(parsed.pending?.inputUnreadable, isFalse);
    final unreadable = TerminalModelMenuState.fromJson({
      'pending': {'waitReason': 'inputNotEmpty', 'inputUnreadable': true},
    });
    expect(unreadable.pending?.inputUnreadable, isTrue);
    expect(parsed.lastResult?.status, 'confirmed');

    final empty = TerminalModelMenuState.fromJson({});
    expect(empty.chipLabel, isNull);
    expect(empty.canSwitch, isFalse);
  });

  testWidgets('chip falls back to localized Model label when unread', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: ManagementLocaleScope(
          locale: const Locale('zh', 'TW'),
          child: Scaffold(body: TerminalModelChip(state: null, onTap: () {})),
        ),
      ),
    );
    expect(find.text('模型'), findsOneWidget);
  });

  testWidgets('sheet shows Devin disabled reason with no Send action enabled', (
    tester,
  ) async {
    final devin = TerminalModelMenuState(
      workspaceId: 'ws',
      tabId: 'tab',
      sessionId: 'sess',
      sessionInstanceId: 1,
      agentType: 'devin',
      agentName: 'Devin',
      supportReason: 'Devin CLI cannot be verified for reliable in-session switching without altering config.json.',
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () => showTerminalModelSheet(
                context,
                load: () async => devin,
                onSubmit: (_, _) async {},
                onCancel: () async {},
              ),
              child: const Text('Open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    expect(find.textContaining('config.json'), findsOneWidget);
    final send = tester.widget<FilledButton>(
      find.byKey(const Key('terminal-model-send')),
    );
    expect(send.onPressed, isNull);
  });

  testWidgets(
    'sheet warns defaults persist, submits selection, cancels pending, and refreshes on change stream',
    (tester) async {
      String? sentModel;
      String? sentEffort;
      var cancelled = false;
      var loadCount = 0;
      final changes = StreamController<void>.broadcast();
      addTearDown(changes.close);

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Builder(
              builder: (context) => TextButton(
                onPressed: () => showTerminalModelSheet(
                  context,
                  load: () async {
                    loadCount += 1;
                    return loadCount == 1
                        ? _claudeState(
                            pending: const TerminalModelPending(
                              status: 'queued',
                              waitReason: 'inputNotEmpty',
                            ),
                          )
                        : _claudeState();
                  },
                  onSubmit: (model, effort) async {
                    sentModel = model;
                    sentEffort = effort;
                  },
                  onCancel: () async {
                    cancelled = true;
                  },
                  changes: changes.stream,
                ),
                child: const Text('Open'),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      expect(
        find.text('Future new sessions will also use this setting.'),
        findsOneWidget,
      );
      expect(
        find.text('Waiting: clear text in the Terminal input line first.'),
        findsOneWidget,
      );
      await tester.tap(find.byKey(const Key('terminal-model-cancel')));
      await tester.pumpAndSettle();
      expect(cancelled, isTrue);

      await tester.tap(find.byKey(const Key('terminal-effort-high')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('terminal-model-send')));
      await tester.pumpAndSettle();
      expect(sentModel, isNull);
      expect(sentEffort, 'high');
    },
  );

  testWidgets('sheet refreshes quietly when change stream fires', (
    tester,
  ) async {
    final changes = StreamController<void>.broadcast();
    addTearDown(changes.close);
    var loads = 0;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () => showTerminalModelSheet(
                context,
                load: () async {
                  loads += 1;
                  return loads == 1
                      ? _claudeState(
                          currentModel: 'sonnet',
                          modelsWarming: true,
                        )
                      : _claudeState(
                          lastResult: const TerminalModelResult(
                            status: 'sentUnconfirmed',
                          ),
                        );
                },
                onSubmit: (_, _) async {},
                onCancel: () async {},
                changes: changes.stream,
              ),
              child: const Text('Open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    expect(loads, 1);
    changes.add(null);
    await tester.pumpAndSettle();
    expect(loads, 2);
    expect(find.text('Sent, Unconfirmed'), findsOneWidget);
  });

  Future<void> openAndSendHigh(
    WidgetTester tester,
    TerminalModelMenuState Function() load,
    Stream<void> changes,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () => showTerminalModelSheet(
                context,
                load: () async => load(),
                onSubmit: (_, _) async {},
                onCancel: () async {},
                changes: changes,
              ),
              child: const Text('Open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('terminal-effort-high')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('terminal-model-send')));
    await tester.pumpAndSettle();
  }

  testWidgets('sheet stays open until the switch was sent', (tester) async {
    final changes = StreamController<void>.broadcast();
    addTearDown(changes.close);
    var state = _claudeState();
    await openAndSendHigh(tester, () {
      final loaded = state;
      state = _claudeState(
        pending: const TerminalModelPending(status: 'applying'),
      );
      return loaded;
    }, changes.stream);
    expect(find.text('Sending switch command...'), findsOneWidget);

    state = _claudeState(
      lastResult: const TerminalModelResult(status: 'sentUnconfirmed'),
    );
    changes.add(null);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('terminal-model-send')), findsNothing);
  });

  testWidgets('a menu Agent gets model and level together', (tester) async {
    final changes = StreamController<void>.broadcast();
    addTearDown(changes.close);
    final sent = <(String?, String?)>[];
    var state = const TerminalModelMenuState(
      workspaceId: 'ws',
      tabId: 'tab',
      sessionId: 'sess',
      sessionInstanceId: 1,
      agentType: 'devin',
      agentName: 'Devin',
      currentModel: 'swe-2',
      currentEffort: 'max',
      supportsModel: true,
      supportsEffort: true,
      method: 'pickerMenu',
      models: [
        TerminalModelChoice(
          id: 'swe-2',
          name: 'SWE-2',
          efforts: ['max'],
          cost: 'Free',
        ),
        TerminalModelChoice(
          id: 'gpt-6-luna',
          name: 'GPT-6 Luna',
          efforts: ['low', 'high'],
          cost: r'$5',
          paid: true,
        ),
      ],
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () => showTerminalModelSheet(
                context,
                load: () async => state,
                onSubmit: (model, effort) async => sent.add((model, effort)),
                onCancel: () async {},
                changes: changes.stream,
              ),
              child: const Text('Open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    expect(find.text('SWE-2 · Free'), findsWidgets);
    await tester.tap(find.byKey(const Key('terminal-model-dropdown')));
    await tester.pumpAndSettle();
    await tester.tap(find.text(r'GPT-6 Luna · Paid · $5').last);
    await tester.pumpAndSettle();
    expect(find.text('This model may cost money.'), findsOneWidget);
    expect(
      find.text('Choose a thinking level for this model.'),
      findsOneWidget,
    );
    final send = find.byKey(const Key('terminal-model-send'));
    expect(tester.widget<FilledButton>(send).onPressed, isNull);

    // A refresh in between keeps what the user chose.
    changes.add(null);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('terminal-effort-max')), findsNothing);
    await tester.tap(find.byKey(const Key('terminal-effort-high')));
    await tester.pumpAndSettle();
    state = TerminalModelMenuState(
      workspaceId: 'ws',
      tabId: 'tab',
      sessionId: 'sess',
      sessionInstanceId: 1,
      agentType: 'devin',
      agentName: 'Devin',
      currentModel: 'swe-2',
      currentEffort: 'max',
      supportsModel: true,
      supportsEffort: true,
      method: 'pickerMenu',
      models: state.models,
      lastResult: const TerminalModelResult(
        status: 'failed',
        reason: 'The Agent menu does not list this model.',
        unchanged: true,
      ),
    );
    await tester.ensureVisible(send);
    await tester.tap(send);
    await tester.pumpAndSettle();
    expect(sent, [('gpt-6-luna', 'high')]);
    expect(
      find.textContaining('The current setting was not changed.'),
      findsOneWidget,
    );
    // The present setting is selected again.
    expect(find.byKey(const Key('terminal-effort-max')), findsOneWidget);
    expect(find.byKey(const Key('terminal-effort-high')), findsNothing);
  });

  testWidgets('sheet shows a failed switch at once', (tester) async {
    final changes = StreamController<void>.broadcast();
    addTearDown(changes.close);
    var state = _claudeState();
    await openAndSendHigh(tester, () {
      final loaded = state;
      state = _claudeState(
        lastResult: const TerminalModelResult(
          status: 'failed',
          reason: 'Terminal session closed.',
        ),
      );
      return loaded;
    }, changes.stream);
    expect(
      find.text('Switch failed: Terminal session closed.'),
      findsOneWidget,
    );
    expect(find.byKey(const Key('terminal-model-send')), findsOneWidget);
  });
}
