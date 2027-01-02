import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/external_agents/domain/external_access.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_pane.dart';
import 'package:alera/src/features/projects/application/project_providers.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

class _Host implements RuntimeHostClient {
  _Host({this.enabled = true, this.connector, this.granted = true});

  /// Whether the Agent still has its grant.
  final bool granted;

  bool enabled;
  Map<String, Object?>? connector;
  String? refusal;
  String? secretRefusal;
  String? connectorFailure;
  final List<(String, Map<String, Object?>)> requests = [];
  final StreamController<RuntimeHostEvent> events =
      StreamController<RuntimeHostEvent>.broadcast();

  List<Object?> get sent => [for (final (type, _) in requests) type];

  Map<String, Object?> last(String type) =>
      requests.lastWhere((request) => request.$1 == type).$2;

  @override
  Stream<RuntimeHostEvent> get runtimeEvents => events.stream;

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
    Duration? timeout,
  ]) async {
    requests.add((type, payload));
    switch (type) {
      case 'external.access':
        return <String, Object?>{
          'enabled': enabled,
          'revision': 3,
          'relayState': 'connected',
          'denyGlobs': <String>[],
          'projects': [
            {
              'projectId': 'p1',
              'allowWrite': false,
              'blockedReason':
                  'App: version control holds keys or credentials: a.pem',
            },
          ],
          'agents': [
            {
              'agentId': 'ext_1',
              'displayName': 'Dot',
              'access': 'write',
              'maxConcurrent': 1,
              'grant': granted
                  ? {'grantId': 'g1', 'clientName': 'ChatGPT'}
                  : null,
            },
          ],
          'pendingGrants': [
            {'grantId': 'g2', 'clientName': 'ChatGPT', 'access': 'read'},
          ],
        };
      case 'external.setAccess':
        if (refusal case final refusal?) {
          throw StateError(refusal);
        }
        enabled = payload['enabled']! as bool;
        return <String, Object?>{};
      case 'external.audit':
        return <String, Object?>{
          'items': [
            {
              'id': 1,
              'agentId': 'ext_1',
              'tool': 'read_file',
              'path': 'lib/main.dart',
              'code': 'ok',
            },
          ],
        };
      case 'connector.set':
        connector = <String, Object?>{
          ...?connector,
          ...payload,
          'id': connector?['id'] ?? 'c1',
        };
        return <String, Object?>{
          'connectors': [connector],
        };
      case 'connector.setSecret':
        if (secretRefusal case final refusal?) throw StateError(refusal);
        return <String, Object?>{};
      case 'connector.list':
        if (connectorFailure case final failure?) throw StateError(failure);
        if (connector case final connector?) {
          return <String, Object?>{
            'connectors': [connector],
          };
        }
        throw StateError('Unknown terminal host request: connector.list');
      default:
        return <String, Object?>{};
    }
  }
}

Future<void> _pump(
  WidgetTester tester,
  _Host host, {
  Size size = const Size(1200, 2400),
}) async {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        runtimeHostClientProvider.overrideWithValue(host),
        projectListProvider.overrideWith(
          (ref) => Stream<List<Project>>.value(<Project>[
            Project(
              id: 'p1',
              name: 'App',
              repoPath: '/app',
              createdAt: DateTime(2027),
              updatedAt: DateTime(2027),
            ),
            Project(
              id: 'p2',
              name: 'Tool',
              repoPath: '/tool',
              createdAt: DateTime(2027),
              updatedAt: DateTime(2027),
            ),
          ]),
        ),
      ],
      child: const MaterialApp(
        supportedLocales: supportedAleraLocales,
        localizationsDelegates: <LocalizationsDelegate<dynamic>>[
          AleraLocalizationsDelegate(),
        ],
        home: Scaffold(body: ExternalAgentsSettingsPane()),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> _open(WidgetTester tester, String section) =>
    _press(tester, find.byKey(ValueKey('external-$section-toggle')));

Future<void> _press(WidgetTester tester, Finder finder) async {
  await tester.ensureVisible(finder);
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

void main() {
  test('reads missing and unknown fields as the narrower choice', () {
    final access = ExternalAccess.fromJson(<String, Object?>{
      'enabled': 'yes',
      'later': 1,
      'agents': [
        {'agentId': 'a', 'maxConcurrent': 9},
        'nonsense',
      ],
    });
    expect(access.enabled, isFalse);
    expect(access.agents.single.canWrite, isFalse);
    expect(access.agents.single.maxConcurrent, 4);
    expect(access.projects, isEmpty);
  });

  testWidgets('shows only the switch while off and asks before turning on', (
    tester,
  ) async {
    final host = _Host(enabled: false);
    await _pump(tester, host);
    expect(find.text('Shared Projects'), findsNothing);
    expect(find.text('Added Agents'), findsNothing);

    await _press(tester, find.byKey(const ValueKey('external-agents-enabled')));
    expect(host.sent, isNot(contains('external.setAccess')));
    await _press(tester, find.text('Turn On'));
    expect(host.last('external.setAccess')['enabled'], isTrue);
    expect(host.last('external.setAccess')['expectedRevision'], 3);
    expect(find.text('Shared Projects'), findsOneWidget);
  });

  testWidgets('an Agent whose grant ended is not shown as connected', (
    tester,
  ) async {
    await _pump(tester, _Host(granted: false));
    expect(find.text('Added Agents'), findsOneWidget);
    expect(
      find.text('Not connected. Connect it again from the other service.'),
      findsOneWidget,
    );
    expect(find.textContaining('Last connected'), findsNothing);
  });

  testWidgets('says why a project is blocked and asks before writing', (
    tester,
  ) async {
    final host = _Host();
    await _pump(tester, host);
    expect(
      find.text('Blocked: Version control holds keys or credentials: a.pem'),
      findsOneWidget,
    );

    await _press(tester, find.byKey(const ValueKey('external-project-p1')));
    await _press(tester, find.text('Read And Write').last);
    expect(
      find.textContaining('Passwords written in the code'),
      findsOneWidget,
    );
    final reads = host.sent.where((type) => type == 'external.access').length;
    await _press(tester, find.text('Allow Changes'));
    expect(host.last('external.setAccess')['projects'], [
      {'projectId': 'p1', 'allowWrite': true, 'allowCommands': false},
    ]);
    expect(
      host.sent.where((type) => type == 'external.access').length,
      greaterThan(reads),
    );
  });

  testWidgets('lists shared and blocked projects and adds others read only', (
    tester,
  ) async {
    final host = _Host();
    await _pump(tester, host);
    expect(find.text('Shared: 1'), findsOneWidget);
    expect(find.byKey(const ValueKey('external-project-p2')), findsNothing);
    await _press(tester, find.byKey(const ValueKey('external-project-add')));
    await _press(tester, find.text('Tool').last);
    await _press(tester, find.text('Share').last);
    expect(host.last('external.setAccess')['projects'], [
      {'projectId': 'p1', 'allowWrite': false, 'allowCommands': false},
      {'projectId': 'p2', 'allowWrite': false, 'allowCommands': false},
    ]);
  });

  testWidgets('keeps the permission of an existing Agent when reconnecting', (
    tester,
  ) async {
    final host = _Host();
    await _pump(tester, host);
    await _press(tester, find.byKey(const ValueKey('external-confirm-g2')));
    await _press(tester, find.byKey(const ValueKey('external-grant-agent')));
    await _press(tester, find.text('Dot').last);
    await _press(tester, find.text('Confirm Connection').last);
    expect(host.last('external.confirmGrant'), {
      'grantId': 'g2',
      'access': 'write',
      'agentId': 'ext_1',
    });
  });

  testWidgets('asks before revoking and lists recent calls', (tester) async {
    final host = _Host();
    await _pump(tester, host);
    await _press(tester, find.byKey(const ValueKey('external-revoke-ext_1')));
    expect(host.sent, isNot(contains('external.revokeAgent')));
    await _press(tester, find.text('Revoke').last);
    expect(host.last('external.revokeAgent'), {'agentId': 'ext_1'});

    await _press(
      tester,
      find.byKey(const ValueKey('external-advanced-toggle')),
    );
    expect(find.textContaining('lib/main.dart'), findsOneWidget);
  });

  testWidgets('hides Slack where the Host has no connector requests', (
    tester,
  ) async {
    await _pump(tester, _Host());
    expect(find.text('Slack Wake And Notices'), findsNothing);
    expect(find.text('Text For Dot'), findsOneWidget);
  });

  testWidgets('never shows a stored token and clears a pasted one', (
    tester,
  ) async {
    final host = _Host(
      connector: <String, Object?>{
        'id': 'c1',
        'kind': 'slack',
        'hasUserToken': true,
      },
    );
    await _pump(tester, host);
    await _open(tester, 'slack');
    final field = find.byKey(const ValueKey('external-slack-userToken'));
    expect(tester.widget<TextField>(field).controller!.text, isEmpty);
    expect(tester.widget<TextField>(field).obscureText, isTrue);
    await tester.ensureVisible(field);
    await tester.enterText(field, 'xoxp-secret');
    await _press(
      tester,
      find.byKey(const ValueKey('external-slack-save-userToken')),
    );
    expect(host.last('connector.setSecret'), {
      'connectorId': 'c1',
      'secret': 'userToken',
      'value': 'xoxp-secret',
    });
    expect(tester.widget<TextField>(field).controller!.text, isEmpty);
  });

  testWidgets('says why Alera turned Slack off and that no project is served', (
    tester,
  ) async {
    final host = _Host(
      connector: <String, Object?>{'id': 'c1', 'kind': 'slack'},
    );
    await _pump(tester, host);
    await _open(tester, 'slack');
    expect(
      find.text('No project is chosen, so Slack serves no work at all.'),
      findsOneWidget,
    );

    host.connector = <String, Object?>{
      'id': 'c1',
      'kind': 'slack',
      'problem': 'channel_not_found',
    };
    host.events.add(
      const RuntimeHostEvent('connectorsChanged', <String, Object?>{}),
    );
    await tester.pumpAndSettle();
    expect(
      find.text(
        'Slack cannot post to this channel. Check the channel. (channel_not_found)',
      ),
      findsOneWidget,
    );

    await _press(
      tester,
      find.byKey(const ValueKey('external-slack-project-p1')),
    );
    await _press(tester, find.byKey(const ValueKey('external-slack-save')));
    expect(host.last('connector.set')['connectorId'], 'c1');
    expect(host.last('connector.set')['projects'], ['p1']);
  });

  testWidgets('turns Slack off at once and keeps the unsaved input', (
    tester,
  ) async {
    final host = _Host(
      connector: <String, Object?>{
        'id': 'c1',
        'kind': 'slack',
        'enabled': true,
        'hasUserToken': true,
        'config': {'channelId': 'C123', 'dotMemberId': 'U123'},
      },
    );
    await _pump(tester, host);
    await _open(tester, 'slack');
    final channel = find.byKey(const ValueKey('external-slack-channel'));
    await tester.enterText(channel, 'C999');
    await tester.pump();
    expect(find.text('Not saved yet.'), findsOneWidget);

    await _press(tester, find.byKey(const ValueKey('external-slack-enabled')));
    expect(host.last('connector.set')['enabled'], isFalse);
    expect((host.last('connector.set')['config']! as Map)['channelId'], 'C123');
    expect(tester.widget<TextField>(channel).controller!.text, 'C999');
  });

  testWidgets('confirms a new channel while Slack is on', (tester) async {
    final host = _Host(
      connector: <String, Object?>{
        'id': 'c1',
        'kind': 'slack',
        'enabled': true,
        'hasUserToken': true,
        'config': {'channelId': 'C123', 'dotMemberId': 'U123'},
      },
    );
    await _pump(tester, host);
    await _open(tester, 'slack');
    await tester.enterText(
      find.byKey(const ValueKey('external-slack-channel')),
      'C999',
    );
    await _press(tester, find.byKey(const ValueKey('external-slack-save')));
    expect(host.sent, isNot(contains('connector.set')));
    await _press(tester, find.text('Save').last);
    expect(host.sent, contains('connector.set'));
  });

  testWidgets('says why a secret was refused and clears the field', (
    tester,
  ) async {
    final host = _Host(
      connector: <String, Object?>{'id': 'c1', 'kind': 'slack'},
    )..secretRefusal = 'The credential store of this computer refused.';
    await _pump(tester, host);
    await _open(tester, 'slack');
    final field = find.byKey(const ValueKey('external-slack-userToken'));
    await tester.ensureVisible(field);
    await tester.enterText(field, 'xoxp-secret');
    await _press(
      tester,
      find.byKey(const ValueKey('external-slack-save-userToken')),
    );
    expect(
      find.text('The credential store of this computer refused.'),
      findsOneWidget,
    );
    expect(tester.widget<TextField>(field).controller!.text, isEmpty);
  });

  testWidgets('stores the subagent choice before Slack is set up', (
    tester,
  ) async {
    final host = _Host(connector: <String, Object?>{'kind': 'other'});
    await _pump(tester, host);
    await _open(tester, 'texts');
    await _press(tester, find.byKey(const ValueKey('external-use-subagents')));
    expect(host.last('connector.set')['enabled'], isFalse);
    expect(
      (host.last('connector.set')['config']! as Map)['useSubagents'],
      isFalse,
    );
    expect(
      find.text('One item at once, because Dot may not start subagents.'),
      findsOneWidget,
    );
  });

  testWidgets('keeps the input when Slack cannot be read for a moment', (
    tester,
  ) async {
    final host = _Host(
      connector: <String, Object?>{'id': 'c1', 'kind': 'slack'},
    );
    await _pump(tester, host);
    await _open(tester, 'slack');
    final channel = find.byKey(const ValueKey('external-slack-channel'));
    await tester.enterText(channel, 'C999');
    host.connectorFailure = 'Terminal host error.';
    host.events.add(
      const RuntimeHostEvent('connectorsChanged', <String, Object?>{}),
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('external-slack-retry')), findsOneWidget);
    expect(tester.widget<TextField>(channel).controller!.text, 'C999');
  });

  testWidgets('copies the instructions that match the subagent switch', (
    tester,
  ) async {
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied = (call.arguments as Map<Object?, Object?>)['text'] as String?;
        }
        return null;
      },
    );
    await _pump(tester, _Host());
    await _open(tester, 'texts');
    final copy = find.byKey(const ValueKey('external-copy-instructions'));
    await _press(tester, copy);
    expect(copied, contains('【開新 agent】'));
    await _press(tester, find.byKey(const ValueKey('external-use-subagents')));
    await _press(tester, copy);
    expect(copied, isNot(contains('【開新 agent】')));
    expect(copied, contains('Do not start subagents.'));
  });

  testWidgets('fits a narrow window', (tester) async {
    await _pump(
      tester,
      _Host(connector: <String, Object?>{'id': 'c1', 'kind': 'slack'}),
      size: const Size(420, 2400),
    );
    await _open(tester, 'texts');
    await _open(tester, 'slack');
    await _open(tester, 'advanced');
    expect(tester.takeException(), isNull);
  });
}
