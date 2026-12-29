import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/src/management_native_problem.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' hide main;

ManagementJson codex(ManagementJson? problem) => {
  'provider': 'codex',
  'available': problem == null,
  'connection': problem == null ? 'native' : null,
  'nativeProblem': problem,
  'discovery': {
    'status': problem == null ? 'available' : 'cliOnly',
    'cliAvailable': true,
    'adapterPackage': '@agentclientprotocol/codex-acp',
  },
  'probe': {'status': 'notTested', 'handshakeVerified': false},
};

const unanswered = {
  'problem': 'unanswered',
  'program': 'codex',
  'found': null,
  'needed': '0.178.0',
  'command': null,
};
const outdated = {
  'problem': 'outdated',
  'program': 'codex',
  'found': '0.170.2',
  'needed': '0.178.0',
  'command': 'codex update',
};

void main() {
  testWidgets('settings say what is wrong and look again by themselves', (
    tester,
  ) async {
    ManagementJson? problem = unanswered;
    var looks = 0;
    final client = ManagementAgentClient((method, _, _) async {
      return switch (method) {
        'managementAgent.sessions' => {'items': <Object?>[]},
        'managementAgent.preferences' => {
          'revision': 7,
          'preferences': {
            'defaultProvider': 'codex',
            'mcpEnabled': true,
            'adapterPaths': <String, Object?>{},
          },
        },
        'managementAgent.providers' => {
          'preferencesRevision': 7,
          'items': [if (++looks > 0) codex(problem)],
        },
        _ => throw StateError('Unexpected request: $method'),
      };
    });
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 900,
            height: 580,
            child: ManagementAgentPanel(
              client: client,
              memory: ManagementSessionMemory(),
              expanded: true,
              onClose: () {},
            ),
          ),
        ),
      ),
    );
    await wait(tester);
    await tester.tap(find.byTooltip('Settings'));
    await wait(tester);
    expect(
      find.textContaining('did not say its version in time'),
      findsOneWidget,
    );
    // Installing an adapter would not help.
    expect(find.textContaining('codex-acp'), findsNothing);
    final before = looks;
    problem = outdated;
    await tester.pump(const Duration(seconds: 10));
    await wait(tester);
    expect(looks, greaterThan(before));
    expect(
      find.text(
        'Codex 0.170.2 is too old. Version 0.178.0 or newer is needed.',
      ),
      findsOneWidget,
    );
    expect(find.text('Update it with: codex update'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a chat that could not start says why', (tester) async {
    final host = Host()
      ..phase = 'failed'
      ..live['error'] = 'codex 0.170.2 is too old.'
      ..live['nativeProblem'] = outdated
      ..provider = 'codex';
    await tester.pumpWidget(chat(host));
    await wait(tester);
    expect(find.text('Update it with: codex update'), findsOneWidget);
    expect(find.text('codex 0.170.2 is too old.'), findsNothing);
    await close(tester);
  });

  testWidgets('a chat through the adapter says why and what helps', (
    tester,
  ) async {
    final host = Host()
      ..live['connection'] = 'acp'
      ..live['nativeProblem'] = outdated
      ..provider = 'codex';
    await tester.pumpWidget(chat(host));
    await wait(tester);
    expect(
      find.textContaining('This chat uses the ACP adapter'),
      findsOneWidget,
    );
    expect(find.textContaining('0.170.2 is too old'), findsOneWidget);
    expect(find.text('Update it with: codex update'), findsOneWidget);
    expect(find.textContaining('This chat keeps its adapter'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a program that does not start is not called slow', (
    tester,
  ) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: ManagementNativeProblem(
          problem: {
            'problem': 'broken',
            'command': 'npm install -g @openai/codex',
          },
          agent: 'Codex',
        ),
      ),
    );
    expect(find.text('Codex is installed but does not start.'), findsOneWidget);
    expect(find.textContaining('Install it again with'), findsOneWidget);
    expect(find.textContaining('adapter'), findsNothing);
  });
}
