import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_history.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

final _source = MobileHistorySource(
  workspaceId: 'ws',
  projectId: 'p',
  provider: 'codex',
  accountId: 'a' * 64,
  providerSessionId: '550e8400-e29b-41d4-a716-446655440001',
);

void main() {
  test(
    'reject raw account paths, unsupported message roles and escaped scope',
    () {
      expect(
        () => MobileHistorySource.fromJson({
          ..._source.toJson(),
          'accountId': 'C:/private/config',
        }),
        throwsFormatException,
      );
      expect(
        () =>
            MobileHistoryMessage.fromJson({'role': 'tool', 'text': 'private'}),
        throwsFormatException,
      );
      expect(
        () => MobileHistorySearchResult.fromJson({
          'workspaceId': 'other',
          'readOnly': true,
          'items': [_source.toJson()],
        }),
        throwsStateError,
      );
    },
  );
  for (final advertised in [false, true]) {
    test(
      'mobile history uses exact workspace and source, explicit read consent and decreasing cursor ($advertised)',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final requests = <Map<String, Object?>>[];
        var wrongScope = false;
        var wrongCursor = false;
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
            final msg = jsonDecode(raw as String) as Map<String, Object?>;
            final type = msg['type'];
            if (![
              'mobile.hello',
              'mobile.agentHistory.access',
              'mobile.agentHistory.search',
              'mobile.agentHistory.preview',
              'mobile.agentHistory.locate',
              'mobile.agentHistory.resume',
            ].contains(type)) {
              return;
            }
            requests.add(msg);
            final response = <String, Object?>{
              if (type == 'mobile.hello')
                'runtimeCapabilities': [
                  if (advertised) mobileAgentHistoryCapability,
                  if (advertised) mobileAgentHistoryGlobalCapability,
                  if (advertised) mobileAgentHistoryRecoveryCapability,
                ]
              else if (type == 'mobile.agentHistory.access') ...{
                'workspaceId': wrongScope
                    ? 'other'
                    : (msg['payload'] as Map)['workspaceId'],
                'deviceId': 'phone',
                'enabled': true,
                'resumeEnabled': true,
                'expiresAt': null,
                'authorization': 'pairedDevice',
              } else if (type == 'mobile.agentHistory.search') ...{
                'workspaceId': (msg['payload'] as Map)['workspaceId'],
                'readOnly': true,
                'scanTruncated': true,
                'items': [
                  {
                    ..._source.toJson(),
                    if (wrongScope) 'workspaceId': 'other',
                    'title': 'Agent task',
                    'goal': 'Repair runtime',
                  },
                ],
              } else if (type == 'mobile.agentHistory.locate' ||
                  type == 'mobile.agentHistory.resume') ...{
                'owner': {
                  ..._source.toJson(),
                  if (wrongScope) 'accountId': 'b' * 64,
                },
                if (type == 'mobile.agentHistory.locate') ...{
                  'found': true,
                  'noAgentStarted': true,
                } else
                  'confirmed': true,
                'tabId': 'saved-tab',
                'sessionId': 'saved-session',
                'conversationId': 'activation',
              } else ...{
                'owner': {
                  ..._source.toJson(),
                  if (wrongScope) 'accountId': 'b' * 64,
                },
                'page': {
                  'readOnly': true,
                  'source': 'nativeProvider',
                  'messages': [
                    {'role': 'assistant', 'text': 'Visible report'},
                  ],
                  'hasMore': true,
                  'nextBefore': wrongCursor ? 100 : 40,
                },
              },
            };
            socket.add(
              jsonEncode({'id': msg['id'], 'ok': true, 'payload': response}),
            );
          });
        });
        final client = await MobileRuntimeClient.connect(
          'ws://${server.address.address}:${server.port}',
        );
        addTearDown(client.dispose);
        await client.authenticate(deviceId: 'phone', deviceToken: 'token');
        expect(client.supportsAgentHistory, advertised);
        if (!advertised) {
          final count = requests.length;
          await expectLater(
            client.loadHistoryAccess('ws'),
            throwsUnsupportedError,
          );
          await expectLater(
            client.searchAgentHistory(workspaceId: 'ws', text: 'repair'),
            throwsUnsupportedError,
          );
          await expectLater(
            client.previewAgentHistory(_source),
            throwsUnsupportedError,
          );
          expect(requests, hasLength(count));
          return;
        }
        final resume = MobileHistoryResumeRequest.create(_source, 'profile');
        wrongScope = true;
        await expectLater(client.locateAgentHistory(_source), throwsStateError);
        await expectLater(client.resumeAgentHistory(resume), throwsStateError);
        wrongScope = false;
        final located = await client.locateAgentHistory(_source);
        expect(located.tabId, 'saved-tab');
        expect(located.conversationId, 'activation');
        expect(requests.last['payload'], _source.toJson());
        final result = await client.resumeAgentHistory(resume);
        expect(result.sessionId, 'saved-session');
        expect(requests.last['payload'], resume.toJson());
        await client.resumeAgentHistory(resume);
        expect(requests.last['payload'], resume.toJson());
        expect(resume.mutationId.length, 36);
        wrongScope = true;
        await expectLater(client.loadHistoryAccess('ws'), throwsStateError);
        wrongScope = false;
        expect((await client.loadHistoryAccess('ws')).usable, true);
        expect(requests.last['payload'], {'workspaceId': 'ws'});
        final globalAccess = await client.loadHistoryAccess(null);
        expect(globalAccess.usable, true);
        expect(globalAccess.expiresAt, isNull);
        expect(globalAccess.resumeEnabled, true);
        expect(requests.last['payload'], isEmpty);
        final global = await client.searchAgentHistory(text: 'repair');
        expect(global.workspaceId, isNull);
        expect(global.items.single.source.workspaceId, 'ws');
        expect(requests.last['payload'], {'text': 'repair', 'maxResults': 100});
        wrongScope = true;
        await expectLater(
          client.searchAgentHistory(
            workspaceId: 'ws',
            text: 'repair',
            provider: 'codex',
          ),
          throwsStateError,
        );
        wrongScope = false;
        final search = await client.searchAgentHistory(
          workspaceId: 'ws',
          text: 'repair',
          provider: 'codex',
        );
        expect(search.items.single.source.matches(_source), true);
        expect(search.scanTruncated, true);
        expect(requests.last['payload'], {
          'workspaceId': 'ws',
          'text': 'repair',
          'provider': 'codex',
          'maxResults': 100,
        });
        wrongScope = true;
        await expectLater(
          client.previewAgentHistory(_source, before: 100),
          throwsStateError,
        );
        wrongScope = false;
        wrongCursor = true;
        await expectLater(
          client.previewAgentHistory(_source, before: 100),
          throwsStateError,
        );
        wrongCursor = false;
        final page = await client.previewAgentHistory(_source, before: 100);
        expect(page.nextBefore, 40);
        expect(page.messages.single.text, 'Visible report');
        expect(requests.last['payload'], {
          ..._source.toJson(),
          'before': 100,
          'maxMessages': 30,
        });
      },
    );
  }
}
