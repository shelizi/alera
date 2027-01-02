import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/peer_access/application/peer_access_providers.dart';
import 'package:alera/src/features/peer_access/infra/runtime_peer_access_repository.dart';
import 'package:alera/src/features/settings/presentation/panes/peer_access_pane.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  Future<_FakePeerRuntimeHostClient> pumpPane(
    WidgetTester tester, {
    _FakePeerRuntimeHostClient? client,
    Locale locale = const Locale('en'),
  }) async {
    tester.view.physicalSize = const Size(1280, 900);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(() {
      tester.view.resetPhysicalSize();
      tester.view.resetDevicePixelRatio();
    });
    client ??= _FakePeerRuntimeHostClient();
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          peerAccessRepositoryProvider.overrideWithValue(
            RuntimePeerAccessRepository(client),
          ),
        ],
        child: MaterialApp(
          locale: locale,
          supportedLocales: supportedAleraLocales,
          localizationsDelegates: const <LocalizationsDelegate<dynamic>>[
            AleraLocalizationsDelegate(),
            DefaultWidgetsLocalizations.delegate,
            DefaultMaterialLocalizations.delegate,
          ],
          home: const Scaffold(body: PeerAccessSettingsPane()),
        ),
      ),
    );
    await tester.pumpAndSettle();
    return client;
  }

  testWidgets('pairs another computer after both digits were compared', (
    tester,
  ) async {
    final client = _FakePeerRuntimeHostClient()
      ..hosts = <Map<String, Object?>>[
        <String, Object?>{
          'runtimeId': 'rt-studio',
          'name': 'Studio',
          'online': true,
          'state': 'new',
          'catalog': null,
        },
      ];
    await pumpPane(tester, client: client);
    expect(find.text('Not Paired'), findsOneWidget);

    await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
    await tester.pumpAndSettle();
    expect(find.text('123456'), findsOneWidget);
    // A tap beside the dialog is no answer.
    await tester.tapAt(const Offset(5, 5));
    await tester.pumpAndSettle();
    expect(find.text('123456'), findsOneWidget);

    await tester.tap(find.text('They Match'));
    await tester.pumpAndSettle();
    final confirmed = client.requestsOfType('peerHosts.confirm').single;
    expect(confirmed['agreed'], isTrue);
    expect(find.text('Waiting For Approval'), findsOneWidget);
  });

  testWidgets('a failed later read keeps the page', (tester) async {
    final client = await pumpPane(tester);
    client.failStatus = true;
    await tester.pump(const Duration(seconds: 30));
    await tester.pumpAndSettle();
    expect(find.text('Other computer access unavailable'), findsNothing);
    expect(find.textContaining('status failed'), findsOneWidget);
  });

  testWidgets('a hidden window reads nothing', (tester) async {
    final client = await pumpPane(tester);
    final before = client.requestsOfType('peerAccess.status').length;
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    await tester.pump(const Duration(seconds: 61));
    expect(client.requestsOfType('peerAccess.status'), hasLength(before));
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
  });

  testWidgets('defaults off and states OS user and non-sandbox risks plainly', (
    tester,
  ) async {
    await pumpPane(tester);

    expect(find.text('Security Notice'), findsOneWidget);
    expect(
      find.textContaining('current user on this computer'),
      findsOneWidget,
    );
    expect(find.textContaining('not a sandbox'), findsWidgets);
    final switchWidget = tester.widget<Switch>(find.byType(Switch).first);
    expect(switchWidget.value, isFalse);
  });

  testWidgets('disables enabling when signed out or private cloud disabled', (
    tester,
  ) async {
    final signedOut = _FakePeerRuntimeHostClient()..signedIn = false;
    await pumpPane(tester, client: signedOut);

    expect(find.text('Sign In Required'), findsOneWidget);
    final switchWidget = tester.widget<Switch>(find.byType(Switch).first);
    expect(switchWidget.onChanged, isNull);
  });

  testWidgets('requires confirmation dialog before enabling and saves draft', (
    tester,
  ) async {
    final client = _FakePeerRuntimeHostClient();
    await pumpPane(tester, client: client);

    await tester.ensureVisible(find.byType(Switch).first);
    await tester.tap(find.byType(Switch).first);
    await tester.pumpAndSettle();
    expect(find.text('Enable Access From Other Computers?'), findsOneWidget);

    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(tester.widget<Switch>(find.byType(Switch).first).value, isFalse);

    await tester.ensureVisible(find.byType(Switch).first);
    await tester.tap(find.byType(Switch).first);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Enable Access'));
    await tester.pumpAndSettle();
    expect(tester.widget<Switch>(find.byType(Switch).first).value, isTrue);

    await tester.tap(find.widgetWithText(FilledButton, 'Save Changes'));
    await tester.pumpAndSettle();
    final sent = client.requestsOfType('peerAccess.update').single;
    expect((sent['settings']! as Map)['enabled'], isTrue);
  });

  testWidgets('requires explicit consent for every risk on risky profiles', (
    tester,
  ) async {
    final client = _FakePeerRuntimeHostClient();
    await pumpPane(tester, client: client);

    for (final key in ['peer-projects-toggle', 'peer-agents-toggle']) {
      await tester.ensureVisible(find.byKey(ValueKey(key)));
      await tester.tap(find.byKey(ValueKey(key)));
      await tester.pumpAndSettle();
    }
    final checkboxes = find.byType(Checkbox);
    // Project checkbox comes first, then safe profile, then risky profile.
    await tester.ensureVisible(checkboxes.at(2));
    await tester.tap(checkboxes.at(2));
    await tester.pumpAndSettle();
    expect(find.text('Confirm Agent Profile Risks'), findsOneWidget);
    expect(find.textContaining('bypassPermissions'), findsWidgets);
    expect(find.textContaining('dontAsk'), findsWidgets);

    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(tester.widget<Checkbox>(checkboxes.at(2)).value, isFalse);

    await tester.tap(checkboxes.at(2));
    await tester.pumpAndSettle();
    await tester.tap(find.text('I Understand And Allow'));
    await tester.pumpAndSettle();
    expect(tester.widget<Checkbox>(checkboxes.at(2)).value, isTrue);

    await tester.tap(find.widgetWithText(FilledButton, 'Save Changes'));
    await tester.pumpAndSettle();
    final settings =
        client.requestsOfType('peerAccess.update').single['settings']! as Map;
    final profiles = settings['profiles']! as Map;
    expect(profiles['prof-risky'], <String>['bypassPermissions', 'dontAsk']);
  });

  testWidgets('approves incoming pairing code and refreshes on event', (
    tester,
  ) async {
    final client = _FakePeerRuntimeHostClient()..includeQuestion = true;
    await pumpPane(tester, client: client);

    expect(find.text('654321'), findsOneWidget);
    await tester.ensureVisible(find.text('Approve'));
    await tester.tap(find.text('Approve'));
    await tester.pumpAndSettle();

    expect(client.requestsOfType('peerAccess.answer').single, <String, Object?>{
      'requestId': 'req-1',
      'code': '654321',
      'agreed': true,
    });
    expect(find.text('654321'), findsNothing);
  });

  testWidgets('revokes with active work choice and shows failed warning', (
    tester,
  ) async {
    final client = _FakePeerRuntimeHostClient()
      ..includeSource = true
      ..nextActiveWorkAction = 'failed';
    await pumpPane(tester, client: client);

    await tester.ensureVisible(find.text('Revoke'));
    await tester.tap(find.text('Revoke'));
    await tester.pumpAndSettle();
    expect(find.text('Stop Active Work'), findsOneWidget);
    expect(find.text('Keep Active Work'), findsOneWidget);
    expect(find.text('Ask In Group Chat'), findsOneWidget);

    await tester.tap(find.text('Stop Active Work'));
    await tester.pumpAndSettle();
    expect(client.requestsOfType('peerAccess.revoke').single, <String, Object?>{
      'runtimeId': 'rt-source',
      'activeWork': 'stop',
    });
    expect(find.textContaining('handling active work failed'), findsOneWidget);
  });

  testWidgets(
    'allows turning off even when signed out with active work prompt',
    (tester) async {
      final client = _FakePeerRuntimeHostClient()
        ..enabled = true
        ..projectIds = <String>['proj-1']
        ..signedIn = false
        ..nextActiveWorkAction = 'asked';
      await pumpPane(tester, client: client);

      final toggle = tester.widget<Switch>(find.byType(Switch).first);
      expect(toggle.value, isTrue);
      expect(toggle.onChanged, isNotNull);

      await tester.ensureVisible(find.byType(Switch).first);
      await tester.tap(find.byType(Switch).first);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Ask In Group Chat'));
      await tester.pumpAndSettle();

      final update = client.requestsOfType('peerAccess.update').single;
      expect((update['settings']! as Map)['enabled'], isFalse);
      expect(update.containsKey('activeWork'), isFalse);
      expect(find.textContaining('group chat'), findsWidgets);
    },
  );

  testWidgets('loads and renders metadata-only audit log on expand', (
    tester,
  ) async {
    final client = _FakePeerRuntimeHostClient();
    await pumpPane(tester, client: client);

    await tester.ensureVisible(find.text('Show Activity Log'));
    await tester.tap(find.text('Show Activity Log'));
    await tester.pumpAndSettle();

    expect(find.text('peerAccess.revoke'), findsOneWidget);
    expect(find.textContaining('work-99'), findsOneWidget);
    expect(find.text('OK'), findsOneWidget);
  });

  testWidgets('offers to connect again after a request expired', (
    tester,
  ) async {
    final client = _FakePeerRuntimeHostClient()
      ..hosts = <Map<String, Object?>>[
        <String, Object?>{
          'runtimeId': 'rt-studio',
          'name': 'Studio',
          'online': true,
          'state': 'confirmed',
          'catalog': null,
        },
      ]
      ..look = 'pairingExpired';
    await pumpPane(tester, client: client);
    expect(find.text('Request Expired'), findsOneWidget);
    expect(find.widgetWithText(FilledButton, 'Connect Again'), findsOneWidget);
  });

  testWidgets('folds the checklists and keeps the save bar for changes', (
    tester,
  ) async {
    await pumpPane(tester);
    expect(find.byType(Checkbox), findsNothing);
    expect(find.textContaining('Selected: 0/'), findsNWidgets(2));
    expect(find.text('Save Changes'), findsNothing);
    final toggle = find.byKey(const ValueKey('peer-projects-toggle'));
    await tester.ensureVisible(toggle);
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.byType(Checkbox).first);
    await tester.tap(find.byType(Checkbox).first);
    await tester.pumpAndSettle();
    expect(find.text('Unsaved changes'), findsOneWidget);
    expect(find.text('Save Changes'), findsOneWidget);
  });

  testWidgets('limits source access and flags outdated profile consent', (
    tester,
  ) async {
    final client = _FakePeerRuntimeHostClient()
      ..enabled = true
      ..projectIds = <String>['proj-1']
      ..profiles = <String, List<String>>{
        'prof-risky': <String>['bypassPermissions'],
      }
      ..includeSource = true;
    await pumpPane(tester, client: client);

    // Named on the folded line too.
    expect(find.textContaining('Needs Reconfirmation: '), findsOneWidget);
    await tester.ensureVisible(
      find.byKey(const ValueKey('peer-agents-toggle')),
    );
    await tester.tap(find.byKey(const ValueKey('peer-agents-toggle')));
    await tester.pumpAndSettle();
    expect(find.text('Needs Reconfirmation'), findsOneWidget);
    expect(find.text('Review Risks'), findsOneWidget);

    await tester.ensureVisible(find.text('Limit Access'));
    await tester.tap(find.text('Limit Access'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('All Allowed Projects'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();

    expect(
      client.requestsOfType('peerAccess.limitSource').single,
      <String, Object?>{
        'runtimeId': 'rt-source',
        'projectIds': <String>['proj-1'],
        'profileIds': null,
      },
    );
  });
}

class _FakePeerRuntimeHostClient implements RuntimeHostClient {
  final StreamController<RuntimeHostEvent> _events =
      StreamController<RuntimeHostEvent>.broadcast();
  final List<_Request> _requests = <_Request>[];

  bool cloudEnabled = true;
  bool failStatus = false;
  bool signedIn = true;
  bool enabled = false;
  bool includeQuestion = false;
  bool includeSource = false;
  List<String> projectIds = <String>[];
  Map<String, List<String>> profiles = <String, List<String>>{};
  String? nextActiveWorkAction;
  List<Map<String, Object?>> hosts = <Map<String, Object?>>[];
  String look = 'waiting';

  List<Map<String, Object?>> requestsOfType(String type) => _requests
      .where((request) => request.type == type)
      .map((request) => request.payload)
      .toList(growable: false);

  @override
  Stream<RuntimeHostEvent> get runtimeEvents => _events.stream;

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
    Duration? timeout,
  ]) async {
    _requests.add(_Request(type, Map<String, Object?>.from(payload)));
    switch (type) {
      case 'peerAccess.status':
        if (failStatus) throw StateError('status failed');
        return _status();
      case 'peerHosts.list':
        return <String, Object?>{'server': 'ok', 'hosts': hosts};
      case 'peerHosts.connect':
        return <String, Object?>{
          'runtimeId': payload['runtimeId'],
          'name': 'Studio',
          'requestId': 'ask-1',
          'code': '123456',
        };
      case 'peerHosts.confirm':
        if (payload['agreed'] == true) {
          hosts = <Map<String, Object?>>[
            for (final host in hosts)
              <String, Object?>{...host, 'state': 'confirmed'},
          ];
        }
        return <String, Object?>{};
      case 'peerHosts.refresh':
        return <String, Object?>{'state': look, 'catalog': null};
      case 'peerAccess.audit':
        return <String, Object?>{
          'items': <Object?>[
            <String, Object?>{
              'at': '2026-12-30T06:00:00Z',
              'runtimeId': 'rt-source',
              'name': 'Laptop',
              'action': 'peerAccess.revoke',
              'workId': 'work-99',
              'outcome': 'ok',
              'reason': null,
            },
          ],
        };
      case 'peerAccess.update':
        final next = payload['settings']! as Map;
        enabled = next['enabled'] == true;
        projectIds = (next['projectIds']! as List).cast<String>();
        final nextProfiles = next['profiles']! as Map;
        profiles = <String, List<String>>{
          for (final entry in nextProfiles.entries)
            entry.key as String: (entry.value as List).cast<String>(),
        };
        _events.add(
          const RuntimeHostEvent('peerAccessChanged', <String, Object?>{}),
        );
        return <String, Object?>{
          ..._status(),
          if (nextActiveWorkAction != null)
            'activeWorkAction': nextActiveWorkAction,
        };
      case 'peerAccess.answer':
        includeQuestion = false;
        if (payload['agreed'] == true) {
          includeSource = true;
        }
        _events.add(
          const RuntimeHostEvent('peerAccessChanged', <String, Object?>{}),
        );
        return _status();
      case 'peerAccess.limitSource':
        _events.add(
          const RuntimeHostEvent('peerAccessChanged', <String, Object?>{}),
        );
        return _status();
      case 'peerAccess.revoke':
      case 'peerAccess.forgetSource':
        includeSource = type == 'peerAccess.revoke';
        _events.add(
          const RuntimeHostEvent('peerAccessChanged', <String, Object?>{}),
        );
        return <String, Object?>{
          ..._status(),
          'activeWork': <Object?>[
            <String, Object?>{'assignmentId': 'a-1', 'title': 'Task'},
          ],
          if (nextActiveWorkAction != null)
            'activeWorkAction': nextActiveWorkAction,
          if (nextActiveWorkAction == 'stop')
            'stoppedAssignmentIds': <String>['a-1'],
        };
      default:
        throw UnimplementedError(type);
    }
  }

  Map<String, Object?> _status() {
    return <String, Object?>{
      'settings': <String, Object?>{
        'enabled': enabled,
        'projectIds': projectIds,
        'profiles': profiles,
        'maxConcurrent': 2,
        'dailyLimit': 20,
      },
      'open': enabled && projectIds.isNotEmpty,
      'cloudEnabled': cloudEnabled,
      'signedIn': signedIn,
      'relay': <String, Object?>{'state': enabled ? 'connected' : 'disabled'},
      'projects': <Object?>[
        <String, Object?>{'id': 'proj-1', 'name': 'Project One'},
      ],
      'profiles': <Object?>[
        <String, Object?>{
          'id': 'prof-safe',
          'name': 'Safe Agent',
          'agentType': 'claude',
          'risks': <String>[],
        },
        <String, Object?>{
          'id': 'prof-risky',
          'name': 'Risky Agent',
          'agentType': 'claude',
          'risks': <String>['bypassPermissions', 'dontAsk'],
        },
      ],
      'sources': <Object?>[
        if (includeSource)
          <String, Object?>{
            'runtimeId': 'rt-source',
            'name': 'Laptop',
            'publicKey': 'pk-1',
            'state': 'allowed',
            'projectIds': null,
            'profileIds': null,
            'approvedAt': '2026-12-29T00:00:00Z',
            'lastSeenAt': null,
          },
      ],
      'question': includeQuestion
          ? <String, Object?>{
              'runtimeId': 'rt-source',
              'name': 'Laptop',
              'requestId': 'req-1',
              'code': '654321',
              'expiresAt': DateTime.now()
                  .toUtc()
                  .add(const Duration(minutes: 5))
                  .toIso8601String(),
            }
          : null,
    };
  }
}

final class const _Request(
  final String type,
  final Map<String, Object?> payload,
);
