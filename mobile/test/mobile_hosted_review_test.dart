import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_hosted_reviews_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

Map<String, Object?> row() => {
  'number': 7,
  'url': 'https://github.com/owner/repo/pull/7',
  'title': 'Review title',
  'state': 'open',
  'author': 'contributor',
  'headBranch': 'feature',
  'baseBranch': 'main',
  'headSha': 'a' * 40,
  'mergeable': 'mergeable',
  'sameRepository': true,
};
Map<String, Object?> list() => {
  'workspaceId': 'ws',
  'repository': 'owner/repo',
  'branch': 'feature',
  'reviews': [row()],
  'limited': false,
  'linkedNumber': 7,
};
Map<String, Object?> detail() => {
  'workspaceId': 'ws',
  'repository': 'owner/repo',
  'branch': 'feature',
  'review': {
    ...row(),
    'body': 'Review description',
    'bodyTruncated': false,
    'checks': [
      {'name': 'Build', 'status': 'COMPLETED', 'conclusion': 'SUCCESS'},
    ],
    'checksTruncated': false,
  },
};

final class _Client implements MobileHostedReviewClient {
  @override
  bool get supportsWorkspaceGitHostedReview => true;
  @override
  Future<MobileHostedReviewList> hostedReviews(String workspaceId) async =>
      MobileHostedReviewList.parse(list(), workspaceId);
  @override
  Future<MobileHostedReviewDetail> hostedReviewDetail(
    MobileHostedReviewList snapshot,
    int number,
  ) async => MobileHostedReviewDetail.parse(
    detail(),
    workspaceId: snapshot.workspaceId,
    repository: snapshot.repository,
    number: number,
  );
}

void main() {
  test(
    'hosted review receipts reject different workspace, repo, number and URL',
    () {
      expect(
        MobileHostedReviewList.parse(list(), 'ws').reviews.single.number,
        7,
      );
      expect(
        () => MobileHostedReviewList.parse(list(), 'other'),
        throwsFormatException,
      );
      final wrong = list()
        ..['reviews'] = [row()..['url'] = 'https://example.invalid/7'];
      expect(
        () => MobileHostedReviewList.parse(wrong, 'ws'),
        throwsFormatException,
      );
      expect(
        () => MobileHostedReviewDetail.parse(
          detail(),
          workspaceId: 'ws',
          repository: 'owner/other',
          number: 7,
        ),
        throwsFormatException,
      );
      expect(
        () => MobileHostedReviewDetail.parse(
          detail(),
          workspaceId: 'ws',
          repository: 'owner/repo',
          number: 8,
        ),
        throwsFormatException,
      );
      expect(
        MobileHostedReviewDetail.parse(
          detail(),
          workspaceId: 'ws',
          repository: 'owner/repo',
          number: 7,
        ).checks.single.displayState,
        'SUCCESS',
      );
    },
  );
  testWidgets('list opens review details and renders CI status', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: MobileHostedReviewBrowser(client: _Client(), workspaceId: 'ws'),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('owner/repo'), findsOneWidget);
    await tester.tap(find.text('#7 Review title'));
    await tester.pumpAndSettle();
    expect(find.text('Review description'), findsOneWidget);
    expect(find.text('CI Checks'), findsOneWidget);
    expect(find.text('Build'), findsOneWidget);
    expect(find.text('Success'), findsOneWidget);
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
    expect(find.text('#7 Review title'), findsOneWidget);
  });
  test('loopback Host capability and exact review requests', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final sockets = <WebSocket>[], clients = <MobileRuntimeClient>[];
    final requests = <Map<String, Object?>>[];
    var support = false;
    server.listen((request) async {
      final socket = await WebSocketTransformer.upgrade(request);
      sockets.add(socket);
      socket.listen((raw) {
        final message = jsonDecode(raw as String) as Map<String, Object?>;
        final type = message['type'];
        final payload = message['payload'] as Map<String, Object?>?;
        Map<String, Object?> result = {};
        if (type == 'mobile.hello') {
          result = {
            'runtimeCapabilities': [
              if (support) mobileWorkspaceGitHostedReviewCapability,
            ],
          };
        } else if (type == 'mobile.workspaceGit.hostedReviews') {
          requests.add(payload!);
          result = payload.containsKey('number') ? detail() : list();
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
      final endpoint = 'ws://${server.address.address}:${server.port}';
      final client = await MobileRuntimeClient.connect(endpoint);
      clients.add(client);
      await client.authenticate(
        deviceId: 'fixture-phone',
        deviceToken: 'fixture-token',
      );
      return client;
    }

    final legacy = await connect();
    expect(legacy.supportsWorkspaceGitHostedReview, false);
    await expectLater(legacy.hostedReviews('ws'), throwsUnsupportedError);
    expect(requests, isEmpty);
    support = true;
    final client = await connect();
    final snapshot = await client.hostedReviews('ws');
    await expectLater(
      client.hostedReviewDetail(snapshot, 8),
      throwsFormatException,
    );
    final result = await client.hostedReviewDetail(snapshot, 7);
    expect(result.review.number, 7);
    expect(requests, [
      {'workspaceId': 'ws'},
      {'workspaceId': 'ws', 'expectedRepository': 'owner/repo', 'number': 7},
    ]);
  });
}
