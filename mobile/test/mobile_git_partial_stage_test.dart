import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

final selection = MobileGitPartialStageSelection(
  workspaceId: 'ws',
  relativePath: 'src/a.dart',
  area: MobileGitDiffArea.unstaged,
  fullContext: false,
  patchSha256: 'a' * 64,
  anchorSide: 'before',
  anchorLine: 2,
  anchorText: '-old',
  lineIndex: 0,
);
Map<String, Object?> reviewReceipt() => {
  'selection': selection.toJson(),
  'token': 'b' * 64,
  'removedCount': 1,
  'addedCount': 1,
  'choices': [
    {'index': 0, 'before': 'old', 'after': 'new'},
  ],
  'candidateSha256': 'c' * 64,
};
Map<String, Object?> applyReceipt() => {
  'selection': selection.toJson(),
  'token': 'b' * 64,
  'indexBlobOid': 'd' * 40,
  'applied': true,
};

void main() {
  test('partial stage receipts bind exact selection and reject mismatched choices or token', () {
    final review = MobileGitPartialStageReview.parse(
      reviewReceipt(),
      selection,
    );
    expect(review.choices.single.after, 'new');
    expect(review.validateApplied(applyReceipt()), 'd' * 40);
    final wrong = reviewReceipt()
      ..['selection'] = {...selection.toJson(), 'lineIndex': null};
    expect(
      () => MobileGitPartialStageReview.parse(wrong, selection),
      throwsFormatException,
    );
    expect(
      () => MobileGitPartialStageReview.parse(
        reviewReceipt()
          ..['choices'] = [
            {'index': 1, 'before': 'old', 'after': 'new'},
          ],
        selection,
      ),
      throwsFormatException,
    );
    expect(
      () => review.validateApplied(applyReceipt()..['token'] = 'e' * 64),
      throwsFormatException,
    );
  });
  test(
    'real loopback WebSocket gates legacy capability and explicit confirmation',
    () async {
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final sockets = <WebSocket>[], clients = <MobileRuntimeClient>[];
      final calls = <String>[];
      var support = false;
      var badReceipt = false;
      server.listen((request) async {
        final socket = await WebSocketTransformer.upgrade(request);
        sockets.add(socket);
        socket.listen((raw) {
          final message = jsonDecode(raw as String) as Map<String, Object?>;
          final type = message['type'] as String;
          calls.add(type);
          final payload = message['payload'];
          Map<String, Object?> result = {};
          if (type == 'mobile.hello') {
            result = {
              'runtimeCapabilities': [
                if (support) mobileWorkspaceGitPartialStageCapability,
              ],
            };
          } else if (type == 'mobile.workspaceGit.partialStageReview') {
            expect(payload, {'selection': selection.toJson()});
            result = reviewReceipt();
          } else if (type == 'mobile.workspaceGit.partialStageApply') {
            expect(payload, {
              'selection': selection.toJson(),
              'expectedToken': 'b' * 64,
              'confirmed': true,
            });
            result = applyReceipt();
            if (badReceipt) result['applied'] = false;
          }
          if (message['id'] != null && socket.readyState == WebSocket.open) {
            socket.add(
              jsonEncode({'id': message['id'], 'ok': true, 'payload': result}),
            );
          }
        });
      });
      addTearDown(() async {
        for (final client in clients) {
          await client.dispose();
        }
        for (final socket in sockets) {
          await socket.close();
        }
        await server.close(force: true);
      });
      Future<MobileRuntimeClient> connect() async {
        final client = await MobileRuntimeClient.connect(
          'ws://${server.address.address}:${server.port}',
        );
        clients.add(client);
        await client.authenticate(
          deviceId: 'fixture-phone',
          deviceToken: 'fixture-token',
        );
        return client;
      }

      final legacy = await connect();
      expect(legacy.supportsWorkspaceGitPartialStage, isFalse);
      await expectLater(
        legacy.reviewPartialStage(selection),
        throwsUnsupportedError,
      );
      expect(calls.where((type) => type.contains('partialStage')), isEmpty);
      support = true;
      final client = await connect();
      final review = await client.reviewPartialStage(selection);
      await expectLater(
        client.applyPartialStage(review, confirmed: false),
        throwsFormatException,
      );
      expect(
        calls.where((type) => type.endsWith('partialStageApply')),
        isEmpty,
      );
      expect(await client.applyPartialStage(review, confirmed: true), 'd' * 40);
      badReceipt = true;
      await expectLater(
        client.applyPartialStage(review, confirmed: true),
        throwsFormatException,
      );
      expect(
        calls.where((type) => type.endsWith('partialStageApply')),
        hasLength(2),
      );
    },
  );
}
