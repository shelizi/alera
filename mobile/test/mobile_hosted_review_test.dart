import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_hosted_reviews_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_hosted_review_comment_actions.dart';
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
  'baseSha': 'b' * 40,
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

Map<String, Object?> contentReceipt(MobileHostedReviewContentKind kind) => {
  'workspaceId': 'ws',
  'repository': 'owner/repo',
  'number': 7,
  'baseSha': 'b' * 40,
  'headSha': 'a' * 40,
  'kind': kind.name,
  'content': kind == .comparison
      ? {
          'mergeBaseSha': 'c' * 40,
          'limited': false,
          'files': [
            {
              'path': 'src/a.txt',
              'previousPath': null,
              'status': 'modified',
              'additions': 1,
              'deletions': 1,
              'patch': '@@ -1 +1 @@\n-old\n+new\n',
              'truncated': false,
            },
            {
              'path': 'image.png',
              'previousPath': null,
              'status': 'added',
              'additions': 0,
              'deletions': 0,
              'patch': null,
              'truncated': false,
            },
          ],
        }
      : {
          'conversation': {
            'items': [
              {
                'id': '1',
                'kind': 'conversation',
                'body': 'Looks good',
                'author': 'reviewer',
                'createdAt': '2026-12-14T01:00:00Z',
                'bodyTruncated': false,
                'path': null,
                'line': null,
                'originalLine': null,
                'replyTo': null,
                'state': null,
              },
            ],
            'limited': false,
          },
          'reviews': {'items': [], 'limited': false},
          'inline': {
            'items': [
              {
                'id': '2',
                'kind': 'inline',
                'body': 'Please check this line',
                'author': 'reviewer',
                'createdAt': '2026-12-14T02:00:00Z',
                'bodyTruncated': false,
                'path': 'src/a.txt',
                'line': 9,
                'originalLine': 10,
                'replyTo': '1',
                'state': null,
              },
            ],
            'limited': false,
          },
        },
};

final class _Client implements MobileHostedReviewClient {
  _Client({this.contentSupported = true});
  final bool contentSupported;
  @override
  bool get supportsWorkspaceGitHostedReviewContent => contentSupported;
  @override
  Future<MobileHostedReviewContent> hostedReviewContent(
    MobileHostedReviewList snapshot,
    MobileHostedReview review,
    MobileHostedReviewContentKind kind,
  ) async => MobileHostedReviewContent.parse(
    contentReceipt(kind),
    snapshot: snapshot,
    review: review,
    kind: kind,
  );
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
  commentActionTests();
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
  test('content receipt rejects stale base/head and different category', () {
    final snapshot = MobileHostedReviewList.parse(list(), 'ws');
    final review = snapshot.reviews.single;
    final content = MobileHostedReviewContent.parse(
      contentReceipt(.comparison),
      snapshot: snapshot,
      review: review,
      kind: .comparison,
    );
    expect(content.files.first.patch, contains('+new'));
    expect(content.files.last.patch, isNull);
    expect(content.mergeBaseSha, 'c' * 40);
    for (final key in [
      'baseSha',
      'headSha',
      'repository',
      'workspaceId',
      'number',
      'kind',
    ]) {
      final bad = contentReceipt(.comparison)..[key] = 'invalid';
      expect(
        () => MobileHostedReviewContent.parse(
          bad,
          snapshot: snapshot,
          review: review,
          kind: .comparison,
        ),
        throwsFormatException,
      );
    }
    final comments = MobileHostedReviewContent.parse(
      contentReceipt(.comments),
      snapshot: snapshot,
      review: review,
      kind: .comments,
    ).comments;
    expect(comments.last.replyTo, '1');
    expect(comments.last.line, 9);
  });

  testWidgets('review content browses files and comments and navigates back', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: MobileHostedReviewBrowser(client: _Client(), workspaceId: 'ws'),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('#7 Review title'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Changed Files'));
    await tester.pumpAndSettle();
    expect(find.text('src/a.txt'), findsOneWidget);
    await tester.tap(find.text('src/a.txt'));
    await tester.pumpAndSettle();
    expect(find.byType(MobileGitPatchView), findsOneWidget);
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
    await tester.tap(find.text('image.png'));
    await tester.pumpAndSettle();
    expect(
      find.text('No patch supplied by GitHub (binary or omitted content).'),
      findsOneWidget,
    );
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Review Comments'));
    await tester.pumpAndSettle();
    expect(find.text('Looks good'), findsOneWidget);
    expect(find.text('Please check this line'), findsOneWidget);
    expect(find.text('src/a.txt:9'), findsOneWidget);
    expect(find.text('Reply to #1'), findsOneWidget);
  });

  testWidgets('old Host keeps PR details but hides content actions', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: MobileHostedReviewBrowser(
          client: _Client(contentSupported: false),
          workspaceId: 'ws',
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('#7 Review title'));
    await tester.pumpAndSettle();
    expect(find.text('Review description'), findsOneWidget);
    expect(find.text('Changed Files'), findsNothing);
    expect(find.text('Review Comments'), findsNothing);
  });

  test('loopback Host capability and exact review requests', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final sockets = <WebSocket>[], clients = <MobileRuntimeClient>[];
    final requests = <Map<String, Object?>>[];
    var support = false;
    var contentSupport = false;
    var writeSupport = false;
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
              if (contentSupport)
                mobileWorkspaceGitHostedReviewContentCapability,
              if (writeSupport) mobileWorkspaceGitHostedReviewCommentCapability,
            ],
          };
        } else if (type == 'mobile.workspaceGit.hostedReviews') {
          requests.add(payload!);
          result = payload.containsKey('number') ? detail() : list();
        } else if (type == 'mobile.workspaceGit.hostedReviewComment') {
          requests.add(payload!);
          result = commentReceipt(payload);
        } else if (type == 'mobile.workspaceGit.hostedReviewContent') {
          requests.add(payload!);
          result = contentReceipt(
            MobileHostedReviewContentKind.values.byName(
              payload['kind'] as String,
            ),
          );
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
    expect(client.supportsWorkspaceGitHostedReviewContent, false);
    await expectLater(
      client.hostedReviewContent(snapshot, result.review, .comparison),
      throwsUnsupportedError,
    );
    contentSupport = true;
    final modern = await connect();
    expect(modern.supportsWorkspaceGitHostedReviewContent, true);
    final modernSnapshot = await modern.hostedReviews('ws');
    final modernReview = (await modern.hostedReviewDetail(
      modernSnapshot,
      7,
    )).review;
    final files = await modern.hostedReviewContent(
      modernSnapshot,
      modernReview,
      .comparison,
    );
    expect(files.files.length, 2);
    final submission = MobileHostedReviewCommentSubmission(
      snapshot: modernSnapshot,
      review: modernReview,
      attemptId: 'a' * 32,
      body: 'Loopback only',
    );
    expect(modern.supportsWorkspaceGitHostedReviewComment, false);
    await expectLater(
      modern.submitHostedReviewComment(submission),
      throwsUnsupportedError,
    );
    writeSupport = true;
    final writer = await connect();
    expect(writer.supportsWorkspaceGitHostedReviewComment, true);
    final posted = await writer.submitHostedReviewComment(submission);
    expect(posted.body, 'Loopback only');
    expect(requests, [
      {'workspaceId': 'ws'},
      {'workspaceId': 'ws', 'expectedRepository': 'owner/repo', 'number': 7},
      {'workspaceId': 'ws'},
      {'workspaceId': 'ws', 'expectedRepository': 'owner/repo', 'number': 7},
      {
        'workspaceId': 'ws',
        'expectedRepository': 'owner/repo',
        'number': 7,
        'baseSha': 'b' * 40,
        'headSha': 'a' * 40,
        'kind': 'comparison',
      },
      submission.toJson(),
    ]);
  });
}

Map<String, Object?> commentReceipt(Map<String, Object?> request) {
  final parent = request['replyTo'];
  return {
    'workspaceId': request['workspaceId'],
    'repository': request['expectedRepository'],
    'number': request['number'],
    'baseSha': request['baseSha'],
    'headSha': request['headSha'],
    'attemptId': request['attemptId'],
    'comment': {
      'id': '99',
      'kind': parent == null ? 'conversation' : 'inline',
      'body': request['body'],
      'bodyTruncated': false,
      'author': 'fixture-user',
      'createdAt': '2026-12-15T00:00:00Z',
      'path': parent == null ? null : 'src/a.txt',
      'line': parent == null ? null : 9,
      'originalLine': null,
      'replyTo': parent,
      'state': null,
    },
  };
}

final class _WriteClient extends _Client
    implements MobileHostedReviewCommentClient {
  _WriteClient({this.writable = true});
  final bool writable;
  final submissions = <MobileHostedReviewCommentSubmission>[];
  bool fail = false;
  Completer<MobileHostedReviewComment>? pending;

  @override
  bool get supportsWorkspaceGitHostedReviewComment => writable;
  @override
  Future<MobileHostedReviewComment> submitHostedReviewComment(
    MobileHostedReviewCommentSubmission submission,
  ) async {
    submissions.add(submission);
    if (fail) throw StateError('fixture response lost');
    if (pending case final value?) return value.future;
    return submission.parseReceipt(commentReceipt(submission.toJson()));
  }

  @override
  Future<MobileHostedReviewContent> hostedReviewContent(
    MobileHostedReviewList snapshot,
    MobileHostedReview review,
    MobileHostedReviewContentKind kind,
  ) async {
    final receipt = contentReceipt(kind);
    if (kind == .comments) {
      final content = receipt['content']! as Map<String, Object?>;
      final group = content['inline']! as Map<String, Object?>;
      final row = (group['items']! as List).single as Map<String, Object?>;
      row['replyTo'] = null;
    }
    return MobileHostedReviewContent.parse(
      receipt,
      snapshot: snapshot,
      review: review,
      kind: kind,
    );
  }
}

void commentActionTests() {
  test('submission binds body, target, nonce and reply receipt', () {
    final snapshot = MobileHostedReviewList.parse(list(), 'ws');
    final review = snapshot.reviews.single;
    final submission = MobileHostedReviewCommentSubmission(
      snapshot: snapshot,
      review: review,
      attemptId: 'c' * 32,
      body: 'hello\r\nworld',
      replyTo: '2',
    );
    expect(submission.body, 'hello\nworld');
    final receipt = commentReceipt(submission.toJson());
    expect(submission.parseReceipt(receipt).replyTo, '2');
    expect(
      () => submission.parseReceipt({...receipt, 'attemptId': 'd' * 32}),
      throwsFormatException,
    );
    expect(
      () => submission.parseReceipt({...receipt, 'headSha': 'd' * 40}),
      throwsFormatException,
    );
    final wrong = commentReceipt(submission.toJson());
    (wrong['comment']! as Map<String, Object?>)['replyTo'] = '3';
    expect(() => submission.parseReceipt(wrong), throwsFormatException);
    for (final body in ['', '  ', '字' * 3000, '\u0000']) {
      expect(
        () => MobileHostedReviewCommentSubmission(
          snapshot: snapshot,
          review: review,
          attemptId: 'c' * 32,
          body: body,
        ),
        throwsFormatException,
      );
    }
  });

  test(
    'owner serializes writes, merges receipt and blocks uncertain replay',
    () async {
      final snapshot = MobileHostedReviewList.parse(list(), 'ws');
      final client = _WriteClient();
      final owner = MobileHostedReviewCommentActions(
        client: client,
        snapshot: snapshot,
        review: snapshot.reviews.single,
        newAttemptId: () => 'a' * 32,
      );
      final pending = Completer<MobileHostedReviewComment>();
      client.pending = pending;
      final sending = owner.submit('draft');
      expect(owner.busy, true);
      await expectLater(owner.submit('duplicate'), throwsStateError);
      expect(client.submissions.length, 1);
      final request = client.submissions.single;
      pending.complete(request.parseReceipt(commentReceipt(request.toJson())));
      final comment = await sending;
      expect(owner.canSubmit, true);
      expect(owner.mergeVisible([]).single.body, 'draft');
      expect(owner.mergeVisible([comment]).length, 1);

      client.pending = null;
      client.fail = true;
      await expectLater(owner.submit('uncertain'), throwsStateError);
      expect(owner.unconfirmedDraft, 'uncertain');
      expect(owner.canSubmit, false);
      await expectLater(owner.submit('again'), throwsStateError);
      expect(client.submissions.length, 2);
      expect(owner.acknowledgeUnconfirmed, throwsStateError);
      owner.discussionRefreshed();
      expect(owner.canAcknowledge, true);
      owner.acknowledgeUnconfirmed();
      expect(owner.canSubmit, true);
    },
  );

  testWidgets('new comment requires explicit send; root reply is bound', (
    tester,
  ) async {
    final client = _WriteClient();
    await tester.pumpWidget(
      MaterialApp(
        home: MobileHostedReviewBrowser(client: client, workspaceId: 'ws'),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('#7 Review title'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Review Comments'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('New Comment'));
    await tester.pumpAndSettle();
    final input = find.byKey(const ValueKey('hosted-review-comment-body'));
    await tester.enterText(input, 'Cancelled');
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(client.submissions, isEmpty);
    await tester.tap(find.text('New Comment'));
    await tester.pumpAndSettle();
    await tester.enterText(input, 'New discussion comment');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Send Comment'));
    await tester.pumpAndSettle();
    expect(client.submissions.single.body, 'New discussion comment');
    expect(client.submissions.single.replyTo, isNull);
    expect(find.text('New discussion comment'), findsOneWidget);
    await tester.ensureVisible(find.text('Reply'));
    await tester.tap(find.text('Reply'));
    await tester.pumpAndSettle();
    await tester.enterText(input, 'Reply body');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Send Reply'));
    await tester.pumpAndSettle();
    expect(client.submissions.last.replyTo, '2');
    expect(client.submissions.last.body, 'Reply body');
  });

  testWidgets(
    'unconfirmed write requires refreshed discussion acknowledgement',
    (tester) async {
      final client = _WriteClient()..fail = true;
      await tester.pumpWidget(
        MaterialApp(
          home: MobileHostedReviewBrowser(client: client, workspaceId: 'ws'),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('#7 Review title'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Review Comments'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('New Comment'));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('hosted-review-comment-body')),
        'Lost response draft',
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Send Comment'));
      await tester.pumpAndSettle();
      expect(client.submissions.length, 1);
      expect(find.text('Comment delivery not confirmed'), findsOneWidget);
      final button = find.widgetWithText(FilledButton, 'New Comment');
      expect(tester.widget<FilledButton>(button).onPressed, isNull);
      await tester.tap(find.byTooltip('Refresh Pull Requests'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Comment delivery not confirmed'));
      await tester.pumpAndSettle();
      expect(find.text('Lost response draft'), findsOneWidget);
      await tester.tap(find.text('I Checked the Discussion'));
      await tester.pumpAndSettle();
      expect(tester.widget<FilledButton>(button).onPressed, isNotNull);
      expect(client.submissions.length, 1);
    },
  );

  testWidgets('read-only Host keeps comments but hides write actions', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: MobileHostedReviewBrowser(
          client: _WriteClient(writable: false),
          workspaceId: 'ws',
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('#7 Review title'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Review Comments'));
    await tester.pumpAndSettle();
    expect(find.text('Looks good'), findsOneWidget);
    expect(find.text('New Comment'), findsNothing);
    expect(find.text('Reply'), findsNothing);
  });
}
