import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_git_history_delta.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final refreshSupported in [false, true]) {
    test('saved branch refresh wire and proof validation ($refreshSupported)', () async {
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final sockets = <WebSocket>[];
      final requests = <Map<String, Object?>>[];
      final ids = List.generate(4, (i) => (i + 1).toRadixString(16) * 40);
      final branch = {'name': 'origin/topic', 'remote': false};
      final changed = {'name': 'origin/topic', 'remote': true};
      final original = {
        'count': 2, 'rootsFingerprint': 'a' * 64, 'fingerprint': 'b' * 64,
      };
      final nextProof = {
        'count': 3, 'rootsFingerprint': 'c' * 64, 'fingerprint': 'd' * 64,
      };
      final firstProof = {
        'count': 1, 'rootsFingerprint': 'a' * 64, 'fingerprint': 'e' * 64,
      };
      final switchedProof = {
        'count': 1, 'rootsFingerprint': 'f' * 64, 'fingerprint': '9' * 64,
      };
      Map<String, Object?> commit(String id, List<String> parents) => {
        'id': id, 'summary': 'commit $id', 'message': 'commit $id',
        'author': 'Author', 'timestamp': 10, 'parents': parents,
      };
      Map<String, Object?> ref(Map<String, Object> selected, String tip) => {
        ...selected, 'commitId': tip, 'favorite': false,
      };
      var mode = 'same';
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
          if (type != 'mobile.hello' && type != 'mobile.workspaceGit.history') return;
          final input = (message['payload'] as Map).cast<String, Object?>();
          final known = input['knownSnapshot'];
          final cursor = input['cursor'];
          final Map<String, Object?> response;
          if (type == 'mobile.hello') {
            response = {'runtimeCapabilities': [
              mobileWorkspaceGitHistoryCapability,
              mobileWorkspaceGitBranchHistoryCapability,
              mobileWorkspaceGitHistoryPagingCapability,
              mobileWorkspaceGitSavedBranchHistoryCapability,
              if (refreshSupported) mobileWorkspaceGitSavedBranchRefreshCapability,
              mobileGitHistoryDeltaCapability,
            ]};
          } else {
            requests.add(input);
            response = {
              'branch': 'main', 'branchScope': 'all', 'paged': true,
              'selectedBranch': branch, 'refs': [ref(branch, ids[1])],
              'commits': [], 'truncated': false, 'nextCursor': null,
            };
            if (known == null) {
              if (cursor == null) {
                response.addAll({
                  'commits': [commit(ids[1], [ids[0]])],
                  'snapshot': firstProof, 'truncated': true,
                  'nextCursor': {'offset': 1, 'fingerprint': '1' * 64},
                });
              } else {
                response.addAll({'commits': [commit(ids[0], [])], 'snapshot': original});
              }
            } else if (mode == 'delta' || mode == 'badDelta' || mode == 'deltaChangedSelection') {
              final proof = MobileGitHistorySnapshot.fromJson(nextProof);
              response.addAll({
                'snapshot': nextProof,
                'refs': [ref(branch, ids[2])],
                'historyDelta': {
                  'base': known,
                  'rows': [commit(ids[2], [ids[1]]), [0, 2]],
                  'orderFingerprint': mode == 'badDelta'
                      ? '0' * 64
                      : mobileGitHistoryOrderFingerprint(proof, false, [ids[2], ids[1], ids[0]]),
                },
              });
              if (mode == 'deltaChangedSelection') {
                response['selectedBranch'] = changed;
                response['refs'] = [ref(changed, ids[2])];
              }
            } else if (mode == 'fallback') {
              response.addAll({
                'selectedBranch': changed, 'refs': [ref(changed, ids[3])],
                'commits': [commit(ids[3], [])], 'snapshot': switchedProof,
              });
            } else {
              response.addAll({
                'unchanged': true,
                'snapshot': mode == 'badProof' ? firstProof : known,
                'refs': [ref(branch, mode == 'badTip' ? ids[3] : ids[1])],
              });
              if (mode == 'badSelection') {
                response['selectedBranch'] = changed;
                response['refs'] = [ref(changed, ids[1])];
              }
            }
          }
          socket.add(jsonEncode({'id': message['id'], 'ok': true, 'payload': response}));
        });
      });
      final client = await MobileRuntimeClient.connect(
        'ws://${server.address.address}:${server.port}',
      );
      addTearDown(client.dispose);
      await client.authenticate(deviceId: 'phone', deviceToken: 'token');
      expect(client.supportsWorkspaceGitSavedBranchRefresh, refreshSupported);
      final first = await client.loadWorkspaceGitSavedBranchHistory('ws', 'origin/topic', limit: 1);
      final second = await client.loadWorkspaceGitHistoryPage(
        'ws', scope: MobileGitBranchScope.all, selectedBranch: first.selectedBranch,
        cursor: first.nextCursor, limit: 1,
      );
      final previous = appendMobileGitHistoryPage(first, second);
      expect(previous.commits.map((row) => row.id), [ids[1], ids[0]]);
      expect(previous.snapshot!.count, 2);
      Future<MobileWorkspaceGitHistory> refresh([String saved = 'origin/topic']) =>
          client.refreshWorkspaceGitSavedBranchHistory(
            'ws', saved, previous: previous, limit: 1,
          );
      final before = requests.length;
      if (!refreshSupported) {
        await expectLater(refresh(), throwsArgumentError);
        expect(requests.length, before);
        return;
      }
      final unchanged = await refresh();
      expect(requests.length, before + 1);
      expect(requests.last, {
        'workspaceId': 'ws', 'limit': 1, 'branchScope': 'all',
        'paged': true, 'savedBranchRef': 'origin/topic', 'historyDeltaV1': true,
        'knownSnapshot': previous.snapshot!.toJson(),
      });
      expect(unchanged.commits, same(previous.commits));
      expect(unchanged.snapshot!.count, 2);
      expect(unchanged.unchanged, isFalse);
      mode = 'delta';
      final delta = await refresh();
      expect(delta.commits.map((row) => row.id), [ids[2], ids[1], ids[0]]);
      expect(delta.commits[1], same(previous.commits[0]));
      expect(delta.commits[2], same(previous.commits[1]));
      for (final invalid in ['badProof', 'badTip', 'badSelection', 'badDelta', 'deltaChangedSelection']) {
        mode = invalid;
        await expectLater(refresh(), throwsStateError);
      }
      mode = 'fallback';
      final fallback = await refresh();
      expect(fallback.selectedBranch!.remote, isTrue);
      expect(fallback.commits.single.id, ids[3]);
      await expectLater(refresh('refs/heads/origin/topic'), throwsStateError);
      final beforeInvalid = requests.length;
      await expectLater(refresh('other/topic'), throwsArgumentError);
      expect(requests.length, beforeInvalid);
    });
  }
}
