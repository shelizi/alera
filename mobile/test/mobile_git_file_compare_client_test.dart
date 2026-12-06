import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

final _branch = MobileGitFileCompareBranch(
  name: 'origin/topic',
  remote: true,
  commitId: 'a' * 40,
);
Map<String, Object?> _catalog() => {
  'mode': 'branches',
  'workspaceId': 'ws',
  'instanceId': 'instance',
  'relativePath': 'src/leaf.dart',
  'currentBranch': null,
  'branches': [_branch.toJson()],
};
Map<String, Object?> _reply({bool fullContext = false}) => {
  'mode': 'compare',
  'workspaceId': 'ws',
  'instanceId': 'instance',
  'relativePath': 'src/leaf.dart',
  'branch': _branch.toJson(),
  'status': 'modified',
  'patch': '@@ -1 +1 @@\n-old\n+new',
  'truncated': false,
  'fullContext': fullContext,
  'branchFileExists': true,
  'worktreeFileExists': true,
  'branchBytes': 3,
  'worktreeBytes': 3,
  'worktreeSha256': 'd' * 64,
};
void main() {
  test('exact branch, scope, file presence and limits are validated', () {
    final catalog = MobileGitFileCompareCatalog.fromJson(
      _catalog(),
      workspaceId: 'ws',
      relativePath: 'src/leaf.dart',
    );
    MobileGitFileComparison decode(Map<String, Object?> json) =>
        MobileGitFileComparison.fromJson(
          json,
          catalog: catalog,
          branch: _branch,
          fullContext: false,
        );
    expect(decode(_reply()).status, MobileGitFileCompareStatus.modified);
    for (final invalid in [
      {'instanceId': 'replacement'},
      {'relativePath': 'other.dart'},
      {
        'branch': {..._branch.toJson(), 'remote': false},
      },
      {
        'branch': {..._branch.toJson(), 'commitId': 'b' * 40},
      },
      {'fullContext': true},
      {'worktreeSha256': 'invalid'},
      {'worktreeBytes': 524289},
      {'branchFileExists': false},
    ]) {
      expect(() => decode({..._reply(), ...invalid}), throwsFormatException);
    }
    final unchanged = {..._reply(), 'status': 'identical', 'patch': ''};
    expect(decode(unchanged).status, MobileGitFileCompareStatus.identical);
    final deleted = {
      ..._reply(),
      'status': 'deleted',
      'worktreeFileExists': false,
      'worktreeBytes': null,
      'worktreeSha256': null,
    };
    expect(decode(deleted).status, MobileGitFileCompareStatus.deleted);
    expect(
      () => MobileGitFileCompareCatalog.fromJson(
        {
          ..._catalog(),
          'branches': [_branch.toJson(), _branch.toJson()],
        },
        workspaceId: 'ws',
        relativePath: 'src/leaf.dart',
      ),
      throwsFormatException,
    );
  });

  for (final advertised in [false, true]) {
    test(
      'file comparison capability and exact request acknowledgement ($advertised)',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final requests = <Map<String, Object?>>[];
        var wrong = false;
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
            if (type != 'mobile.hello' &&
                type != 'mobile.workspaceGit.fileCompare') {
              return;
            }
            requests.add(message);
            final input = message['payload'] as Map;
            final payload = type == 'mobile.hello'
                ? {
                    'runtimeCapabilities': [
                      if (advertised) mobileWorkspaceGitFileCompareCapability,
                    ],
                  }
                : input['mode'] == 'branches'
                ? _catalog()
                : {
                    ..._reply(fullContext: input['fullContext'] == true),
                    if (wrong) 'relativePath': 'other.dart',
                  };
            socket.add(
              jsonEncode({'id': message['id'], 'ok': true, 'payload': payload}),
            );
          });
        });
        final client = await MobileRuntimeClient.connect(
          'ws://${server.address.address}:${server.port}',
        );
        addTearDown(client.dispose);
        await client.authenticate(deviceId: 'phone', deviceToken: 'token');
        expect(client.supportsWorkspaceGitFileCompare, advertised);
        if (!advertised) {
          final count = requests.length;
          await expectLater(
            client.loadWorkspaceGitFileCompareBranches(
              'ws',
              relativePath: 'src/leaf.dart',
            ),
            throwsUnsupportedError,
          );
          expect(requests.length, count);
          return;
        }
        final catalog = await client.loadWorkspaceGitFileCompareBranches(
          'ws',
          relativePath: 'src/leaf.dart',
        );
        expect(requests.last['payload'], {
          'mode': 'branches',
          'workspaceId': 'ws',
          'relativePath': 'src/leaf.dart',
        });
        final result = await client.compareWorkspaceGitFile(
          catalog,
          _branch,
          fullContext: true,
        );
        expect(result.fullContext, isTrue);
        expect(requests.last['payload'], {
          'mode': 'compare',
          'workspaceId': 'ws',
          'relativePath': 'src/leaf.dart',
          'expectedInstanceId': 'instance',
          'branch': _branch.toJson(),
          'fullContext': true,
        });
        wrong = true;
        await expectLater(
          client.compareWorkspaceGitFile(catalog, _branch),
          throwsFormatException,
        );
      },
    );
  }
}
