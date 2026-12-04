import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_context.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

const _owner = MobileAgentContextOwner(
  workspaceId: 'ws',
  tabId: 'tab',
  sessionId: 'pty',
  conversationId: 'activation',
);
const _reportAt = '2026-12-04T02:03:04Z';

void main() {
  test('live Context parses the current activation and bounded timeline', () {
    final presence = AgentPresenceSummary.fromJson({
      'handle': 'pty',
      'workspaceId': 'ws',
      'tabId': 'tab',
      'agentType': 'codex',
      'contextOverview': {
        'conversationId': 'activation',
        'goal': 'task',
        'timeline': [
          for (var index = 0; index < 20; index++)
            {'kind': 'report', 'text': 'report $index', 'at': _reportAt},
        ],
      },
    });
    expect(presence.contextOwner!.matches(_owner), true);
    expect(presence.contextOverview!.timeline.length, 16);
  });

  for (final advertised in [false, true]) {
    test(
      'Context RPC verifies owner, requires capability, and sends only a report guard ($advertised)',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final requests = <Map<String, Object?>>[];
        var wrongOwner = false;
        var queued = true;
        addTearDown(() async {
          for (final socket in sockets) {
            await socket.close();
          }
          await server.close(force: true);
        });
        server.listen((request) async {
          final socket = await WebSocketTransformer.upgrade(request);
          sockets.add(socket);
          socket.listen((raw) {
            final message = jsonDecode(raw as String) as Map<String, Object?>;
            final type = message['type'];
            if (![
              'mobile.hello',
              'mobile.agentContext.get',
              'mobile.agentContext.summarize',
            ].contains(type)) {
              return;
            }
            requests.add(message);
            final response = <String, Object?>{
              if (type == 'mobile.hello')
                'runtimeCapabilities': [
                  if (advertised) mobileAgentContextCapability,
                ]
              else if (type == 'mobile.agentContext.get') ...{
                'owner': {
                  ..._owner.toJson(),
                  if (wrongOwner) 'conversationId': 'other',
                },
                'readOnly': true,
                'fromHistory': false,
                'summaryGuard': 'a' * 64,
                'contextOverview': {
                  'goal': 'task',
                  'progress': 'raw report',
                  'timeline': [
                    {'kind': 'report', 'text': 'raw report', 'at': _reportAt},
                  ],
                },
                'summaryJobs': [],
                'summaryResults': [],
              } else ...{
                'queued': queued,
                'requestId': 'req-1',
              },
            };
            socket.add(
              jsonEncode({
                'id': message['id'],
                'ok': true,
                'payload': response,
              }),
            );
          });
        });
        final client = await MobileRuntimeClient.connect(
          'ws://${server.address.address}:${server.port}',
        );
        addTearDown(client.dispose);
        await client.authenticate(deviceId: 'phone', deviceToken: 'token');
        if (!advertised) {
          final count = requests.length;
          await expectLater(
            client.loadAgentContext(_owner),
            throwsUnsupportedError,
          );
          expect(requests, hasLength(count));
          return;
        }
        wrongOwner = true;
        await expectLater(client.loadAgentContext(_owner), throwsStateError);
        wrongOwner = false;
        final snapshot = await client.loadAgentContext(_owner);
        expect(requests.last['payload'], _owner.toJson());
        expect(snapshot.overview.progress, 'raw report');
        final count = requests.length;
        await expectLater(
          client.summarizeAgentContext(
            snapshot,
            overall: false,
            reportAt: 'wrong',
          ),
          throwsStateError,
        );
        expect(requests, hasLength(count));
        final id = await client.summarizeAgentContext(
          snapshot,
          overall: false,
          reportAt: _reportAt,
        );
        expect(id, 'req-1');
        expect(requests.last['payload'], {
          ..._owner.toJson(),
          'summaryGuard': 'a' * 64,
          'overall': false,
          'reportAt': _reportAt,
        });
        queued = false;
        await expectLater(
          client.summarizeAgentContext(snapshot, overall: true),
          throwsStateError,
        );
        expect(requests.last['payload'], {
          ..._owner.toJson(),
          'summaryGuard': 'a' * 64,
          'overall': true,
        });
      },
    );
  }
}
