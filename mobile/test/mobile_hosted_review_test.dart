import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_hosted_review_task_actions.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_hosted_reviews_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_hosted_review_comment_actions.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_hosted_review_comment_pager.dart';
import 'package:alera_shared/review_comment_task_list.dart';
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
  testWidgets('PR UI localizes without changing provider content', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('zh', 'TW'),
        supportedLocales: mobileSupportedLocales,
        localizationsDelegates: GlobalMaterialLocalizations.delegates,
        home: MobileHostedReviewBrowser(client: _Client(), workspaceId: 'ws'),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Pull Request'), findsOneWidget);
    expect(find.text('#7 Review title'), findsOneWidget);
    await tester.tap(find.text('#7 Review title'));
    await tester.pumpAndSettle();
    expect(find.text('審查留言'), findsOneWidget);
    expect(find.text('作者：contributor'), findsOneWidget);
    expect(find.text('feature → main'), findsOneWidget);
    expect(find.text('Review description'), findsOneWidget);
    await tester.tap(find.text('審查留言'));
    await tester.pumpAndSettle();
    expect(find.text('Looks good'), findsOneWidget);
    expect(find.text('所有留言'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  commentActionTests();
  pagingTests();
  nativeDiffTests();
  reviewTaskTests();
  reviewBindingTests();
  commentLocationTests();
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
    var pagingSupport = false;
    var retainedSupport = false;
    var nativeOpenSupport = false;
    var taskSupport = false;
    var bindingSupport = false;
    var wrongBindingReceipt = false;
    var wrongTaskReceipt = false;
    var wrongNativeReceipt = false;
    var wrongRetainedReceipt = false;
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
              if (pagingSupport) mobileWorkspaceGitHostedReviewPagingCapability,
              if (retainedSupport)
                mobileWorkspaceGitRetainedReviewDiffCapability,
              if (nativeOpenSupport)
                mobileWorkspaceGitOpenHostedReviewDiffCapability,
              if (taskSupport) mobileWorkspaceGitHostedReviewTaskCapability,
              if (bindingSupport)
                mobileWorkspaceGitHostedReviewBindingCapability,
            ],
          };
        } else if (type == 'mobile.workspaceGit.hostedReviews') {
          requests.add(payload!);
          result = payload.containsKey('number') ? detail() : list();
        } else if (type == 'mobile.workspaceGit.hostedReviewBinding') {
          requests.add(payload!);
          result = bindingReceipt(payload);
          if (wrongBindingReceipt) result['branch'] = 'different';
        } else if (type == 'mobile.workspaceGit.hostedReviewTask') {
          requests.add(payload!);
          result = taskReceipt(payload);
          if (wrongTaskReceipt) {
            result['comment'] = {
              ...result['comment'] as Map<String, Object?>,
              'id': '2',
            };
          }
        } else if (type == 'mobile.workspaceGit.openHostedReviewDiff') {
          requests.add(payload!);
          result = nativeDiffReceipt(payload);
          if (wrongNativeReceipt) result['headSha'] = 'e' * 40;
        } else if (type == 'mobile.workspaceGit.retainedReviewDiff') {
          requests.add(payload!);
          result = {
            ...payload,
            'includeBranches': false,
            'truncated': false,
            if (wrongRetainedReceipt) 'tabId': 'different-tab',
            if (payload.containsKey('relativePath'))
              'patch': '@@ -1 +1 @@\n-old\n+new'
            else
              'items': [
                {'relativePath': 'src/a.txt', 'status': 'modified'},
              ],
          };
        } else if (type == 'mobile.workspaceGit.hostedReviewCommentPage') {
          requests.add(payload!);
          result = pageReceipt(
            category: MobileHostedReviewCommentCategory.values.byName(
              payload['category'] as String,
            ),
            page: payload['page'] as int,
            items: [pagedComment('conversation', 31)],
          );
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
    await expectLater(
      writer.hostedReviewCommentPage(
        modernSnapshot,
        modernReview,
        .conversation,
        2,
      ),
      throwsUnsupportedError,
    );
    pagingSupport = true;
    final pager = await connect();
    expect(pager.supportsWorkspaceGitHostedReviewPaging, true);
    await expectLater(
      pager.hostedReviewCommentPage(
        modernSnapshot,
        modernReview,
        .conversation,
        1,
      ),
      throwsFormatException,
    );
    final page = await pager.hostedReviewCommentPage(
      modernSnapshot,
      modernReview,
      .conversation,
      2,
    );
    expect(page.items.single.id, '31');
    final retainedSelection = MobileRetainedReviewDiffSelection.fromTab(
      workspaceId: 'ws',
      tabId: 'pr-tab',
      payload: {
        'gitDiffSource': 'pullRequest',
        'gitDiffScope': 'all',
        'gitDiffPullRequestNumber': 7,
        'gitDiffHostedReviewRetentionId': 'c' * 32,
        'gitDiffParentOid': 'b' * 40,
        'gitDiffCommitOid': 'a' * 40,
      },
    )!;
    await expectLater(
      pager.compareRetainedReviewDiff(retainedSelection),
      throwsUnsupportedError,
    );
    retainedSupport = true;
    final retained = await connect();
    expect(retained.supportsWorkspaceGitRetainedReviewDiff, true);
    final comparison = await retained.compareRetainedReviewDiff(
      retainedSelection,
    );
    expect(comparison.items.single.relativePath, 'src/a.txt');
    final patch = await retained.loadRetainedReviewPatch(
      retainedSelection,
      relativePath: 'src/a.txt',
      fullContext: true,
    );
    expect(patch.fullContext, true);
    wrongRetainedReceipt = true;
    await expectLater(
      retained.compareRetainedReviewDiff(retainedSelection),
      throwsFormatException,
    );
    await expectLater(
      retained.openHostedReviewDiff(modernSnapshot, modernReview),
      throwsUnsupportedError,
    );
    nativeOpenSupport = true;
    final native = await connect();
    expect(native.supportsWorkspaceGitOpenHostedReviewDiff, isTrue);
    final opened = await native.openHostedReviewDiff(
      modernSnapshot,
      modernReview,
    );
    expect(opened.tab.id, 'native-pr-tab');
    wrongNativeReceipt = true;
    await expectLater(
      native.openHostedReviewDiff(modernSnapshot, modernReview),
      throwsFormatException,
    );
    final taskSubmission = MobileHostedReviewTaskSubmission(
      snapshot: modernSnapshot,
      review: modernReview,
      comment: MobileHostedReviewComment.parse(taskComment(), 'conversation'),
      attemptId: 'd' * 32,
      itemIndex: 0,
      checked: true,
    );
    await expectLater(
      native.toggleHostedReviewTask(taskSubmission),
      throwsUnsupportedError,
    );
    taskSupport = true;
    final tasks = await connect();
    expect(tasks.supportsWorkspaceGitHostedReviewTask, isTrue);
    expect(
      (await tasks.toggleHostedReviewTask(taskSubmission)).body,
      taskSubmission.changedBody,
    );
    wrongTaskReceipt = true;
    await expectLater(
      tasks.toggleHostedReviewTask(taskSubmission),
      throwsFormatException,
    );
    final bindingSubmission = MobileHostedReviewBindingSubmission(
      snapshot: MobileHostedReviewList.parse(bindingList(linked: 7), 'ws'),
      number: 7,
      dismiss: true,
    );
    await expectLater(
      tasks.setHostedReviewBinding(bindingSubmission),
      throwsUnsupportedError,
    );
    bindingSupport = true;
    final bindings = await connect();
    expect(bindings.supportsWorkspaceGitHostedReviewBinding, isTrue);
    expect(
      (await bindings.setHostedReviewBinding(bindingSubmission)).dismissed,
      isTrue,
    );
    wrongBindingReceipt = true;
    await expectLater(
      bindings.setHostedReviewBinding(bindingSubmission),
      throwsFormatException,
    );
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
      {
        'workspaceId': 'ws',
        'expectedRepository': 'owner/repo',
        'number': 7,
        'baseSha': 'b' * 40,
        'headSha': 'a' * 40,
        'category': 'conversation',
        'page': 2,
      },
      retainedSelection.toJson(),
      retainedSelection.toJson(relativePath: 'src/a.txt', fullContext: true),
      retainedSelection.toJson(),
      nativeDiffRequest(modernSnapshot, modernReview),
      nativeDiffRequest(modernSnapshot, modernReview),
      taskSubmission.toJson(),
      taskSubmission.toJson(),
      bindingSubmission.toJson(),
      bindingSubmission.toJson(),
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

Map<String, Object?> pageReceipt({
  required MobileHostedReviewCommentCategory category,
  required int page,
  required List<Map<String, Object?>> items,
}) => {
  'workspaceId': 'ws',
  'repository': 'owner/repo',
  'number': 7,
  'baseSha': 'b' * 40,
  'headSha': 'a' * 40,
  'category': category.name,
  'page': page,
  'items': items,
  'hasMore': items.length == 30 && page < mobileHostedReviewMaximumPage,
  'capped': items.length == 30 && page == mobileHostedReviewMaximumPage,
};

Map<String, Object?> pagedComment(
  String kind,
  int id, {
  String? parent,
  String? body,
  String time = '2026-12-15T00:00:00Z',
}) => {
  'id': '$id',
  'kind': kind,
  'body': body ?? 'Paged comment $id',
  'author': 'fixture-user',
  'createdAt': time,
  'bodyTruncated': false,
  'path': kind == 'inline' ? 'src/a.txt' : null,
  'line': kind == 'inline' ? 9 : null,
  'originalLine': null,
  'replyTo': parent,
  'state': kind == 'review' ? 'COMMENTED' : null,
};

final class _PagingClient extends _Client
    implements MobileHostedReviewCommentPageClient {
  _PagingClient({this.paging = true});
  final bool paging;
  final calls = <(MobileHostedReviewCommentCategory, int)>[];
  bool failInline = false;
  Completer<MobileHostedReviewCommentPage>? delayed;

  @override
  bool get supportsWorkspaceGitHostedReviewPaging => paging;

  @override
  Future<MobileHostedReviewContent> hostedReviewContent(
    MobileHostedReviewList snapshot,
    MobileHostedReview review,
    MobileHostedReviewContentKind kind,
  ) async {
    final receipt = contentReceipt(kind);
    if (kind == .comments) {
      final groups = receipt['content']! as Map<String, Object?>;
      groups['conversation'] = {
        'limited': true,
        'items': [
          for (var id = 1; id <= 30; id++) pagedComment('conversation', id),
        ],
      };
      groups['inline'] = {
        'limited': true,
        'items': [for (var id = 1; id <= 30; id++) pagedComment('inline', id)],
      };
    }
    return MobileHostedReviewContent.parse(
      receipt,
      snapshot: snapshot,
      review: review,
      kind: kind,
    );
  }

  @override
  Future<MobileHostedReviewCommentPage> hostedReviewCommentPage(
    MobileHostedReviewList snapshot,
    MobileHostedReview review,
    MobileHostedReviewCommentCategory category,
    int page,
  ) async {
    calls.add((category, page));
    if (category == .inline && failInline) {
      throw StateError('fixture inline failure');
    }
    if (delayed case final value?) return value.future;
    final items = category == .conversation
        ? [
            pagedComment('conversation', 30, body: 'Updated overlap'),
            pagedComment('conversation', 31),
          ]
        : [pagedComment('inline', 31, parent: '1', body: 'Later thread reply')];
    return MobileHostedReviewCommentPage.parse(
      pageReceipt(category: category, page: page, items: items),
      snapshot: snapshot,
      review: review,
      category: category,
      page: page,
    );
  }
}

void pagingTests() {
  test(
    'page receipt binds category, number and commits, enforces page limits',
    () {
      final snapshot = MobileHostedReviewList.parse(list(), 'ws');
      final review = snapshot.reviews.single;
      final raw = pageReceipt(
        category: .conversation,
        page: 2,
        items: [pagedComment('conversation', 31)],
      );
      MobileHostedReviewCommentPage parse(Map<String, Object?> value) =>
          MobileHostedReviewCommentPage.parse(
            value,
            snapshot: snapshot,
            review: review,
            category: .conversation,
            page: 2,
          );
      expect(parse(raw).items.single.id, '31');
      for (final invalid in [
        {...raw, 'category': 'inline'},
        {...raw, 'page': 3},
        {...raw, 'headSha': 'c' * 40},
        {...raw, 'hasMore': true},
        {
          ...raw,
          'items': [
            pagedComment('conversation', 31),
            pagedComment('conversation', 31),
          ],
        },
      ]) {
        expect(() => parse(invalid), throwsFormatException);
      }
      final capped = pageReceipt(
        category: .conversation,
        page: 50,
        items: [
          for (var id = 1; id <= 30; id++) pagedComment('conversation', id),
        ],
      );
      expect(
        MobileHostedReviewCommentPage.parse(
          capped,
          snapshot: snapshot,
          review: review,
          category: .conversation,
          page: 50,
        ).capped,
        true,
      );
    },
  );

  test('independent category pages retain successful results and deduplicate overlaps', () async {
    final snapshot = MobileHostedReviewList.parse(list(), 'ws');
    final review = snapshot.reviews.single;
    final client = _PagingClient()..failInline = true;
    final initial = await client.hostedReviewContent(
      snapshot,
      review,
      .comments,
    );
    final pager = MobileHostedReviewCommentPager(
      client: client,
      snapshot: snapshot,
      review: review,
      initial: initial,
    );
    final errors = <Object>[];
    void onError(Object error, StackTrace stack) => errors.add(error);
    await pager.loadMore(null, onError: onError);
    expect(client.calls, [
      (MobileHostedReviewCommentCategory.conversation, 2),
      (MobileHostedReviewCommentCategory.inline, 2),
    ]);
    expect(errors.length, 1);
    expect(
      pager.comments.where((row) => row.kind == 'conversation').length,
      31,
    );
    expect(
      pager.comments
          .singleWhere((row) => row.kind == 'conversation' && row.id == '30')
          .body,
      'Updated overlap',
    );
    expect(pager.hasMore(.conversation), false);
    expect(pager.failed, {MobileHostedReviewCommentCategory.inline});
    expect(pager.nextPage(.inline), 2);
    client.failInline = false;
    await pager.loadMore(null, onError: onError);
    expect(client.calls.last, (MobileHostedReviewCommentCategory.inline, 2));
    expect(pager.hasMore(null), false);
    expect(pager.failed, isEmpty);
    final grouped = groupHostedReviewThreads(pager.comments);
    expect(grouped.first.id, '1');
    expect(grouped[1].body, 'Later thread reply');
    expect(grouped.length, 31);
  });

  test('pager blocks duplicate concurrent loads and keeps separate owners isolated', () async {
    final snapshot = MobileHostedReviewList.parse(list(), 'ws');
    final review = snapshot.reviews.single;
    final client = _PagingClient();
    final initial = await client.hostedReviewContent(
      snapshot,
      review,
      .comments,
    );
    final owner = MobileHostedReviewCommentPager(
      client: client,
      snapshot: snapshot,
      review: review,
      initial: initial,
    );
    final pending = Completer<MobileHostedReviewCommentPage>();
    client.delayed = pending;
    final loading = owner.loadMore(
      .conversation,
      onError: (error, stack) => fail('$error'),
    );
    expect(owner.busy, true);
    await owner.loadMore(
      .conversation,
      onError: (error, stack) => fail('$error'),
    );
    expect(client.calls.length, 1);
    final refreshed = MobileHostedReviewCommentPager(
      client: client,
      snapshot: snapshot,
      review: review,
      initial: initial,
    );
    pending.complete(
      MobileHostedReviewCommentPage.parse(
        pageReceipt(
          category: .conversation,
          page: 2,
          items: [pagedComment('conversation', 31)],
        ),
        snapshot: snapshot,
        review: review,
        category: .conversation,
        page: 2,
      ),
    );
    await loading;
    expect(
      owner.comments.any((row) => row.kind == 'conversation' && row.id == '31'),
      true,
    );
    expect(refreshed.comments.any((row) => row.id == '31'), false);
  });

  testWidgets(
    'filter comments, load another page, group inline replies, refresh',
    (tester) async {
      final client = _PagingClient();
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
      expect(find.text('60 Loaded Comments'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('review-comment-filter')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Conversation').last);
      await tester.pumpAndSettle();
      expect(find.text('30 Loaded Comments'), findsOneWidget);
      await tester.tap(find.text('Load More Comments'));
      await tester.pumpAndSettle();
      expect(client.calls.single, (
        MobileHostedReviewCommentCategory.conversation,
        2,
      ));
      expect(find.text('31 Loaded Comments'), findsOneWidget);
      expect(find.text('Load More Comments'), findsNothing);
      await tester.tap(find.byKey(const ValueKey('review-comment-filter')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Inline').last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Load More Comments'));
      await tester.pumpAndSettle();
      expect(client.calls.last, (MobileHostedReviewCommentCategory.inline, 2));
      expect(find.text('31 Loaded Comments'), findsOneWidget);
      expect(find.text('Later thread reply'), findsOneWidget);
      await tester.tap(find.byTooltip('Refresh Pull Requests'));
      await tester.pumpAndSettle();
      expect(find.text('30 Loaded Comments'), findsOneWidget);
      expect(find.text('Load More Comments'), findsOneWidget);
    },
  );

  testWidgets(
    'old Host discloses first page limit and sends no paging request',
    (tester) async {
      final client = _PagingClient(paging: false);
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
      expect(
        find.textContaining('Update the Host to load more'),
        findsOneWidget,
      );
      expect(find.text('Load More Comments'), findsNothing);
      expect(client.calls, isEmpty);
    },
  );
}

void commentLocationTests() {
  test('review locations accept only safe workspace paths and current line numbers', () {
    MobileHostedReviewComment item(String path, {int? line = 9}) =>
        MobileHostedReviewComment.parse({
          ...pagedComment('inline', 7),
          'path': path,
          'line': line,
          'originalLine': 10,
        }, 'inline');
    expect(item('src/a.txt').currentFileLocation, (
      relativePath: 'src/a.txt',
      line: 9,
    ));
    expect(item('src/a.txt', line: null).currentFileLocation, (
      relativePath: 'src/a.txt',
      line: null,
    ));
    for (final path in [
      '../secret',
      '/etc/passwd',
      r'C:\tmp\secret',
      'src/.git/config',
      'src/../secret',
      'src//a',
      'src/./a',
      'src/\u0001a',
    ]) {
      expect(item(path).currentFileLocation, isNull, reason: path);
    }
    expect(
      MobileHostedReviewComment.parse(
        pagedComment('conversation', 7),
        'conversation',
      ).currentFileLocation,
      isNull,
    );
  });

  testWidgets(
    'open inline comment uses its current working-file path and line',
    (tester) async {
      final opened = <({String relativePath, int? line})>[];
      await tester.pumpWidget(
        MaterialApp(
          home: MobileHostedReviewBrowser(
            client: _Client(),
            workspaceId: 'ws',
            onOpenCommentLocation: (location) async => opened.add(location),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('#7 Review title'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Review Comments'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('review-comment-filter')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Inline').last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Open Comment Location'));
      await tester.pumpAndSettle();
      expect(opened.single, (relativePath: 'src/a.txt', line: 9));
      expect(tester.takeException(), isNull);
    },
  );
}

Map<String, Object?> nativeDiffReceipt(Map<String, Object?> request) => {
  'repository': request['expectedRepository'],
  'number': request['number'],
  'baseSha': request['baseSha'],
  'headSha': request['headSha'],
  'reused': false,
  'workspace': {
    'id': request['workspaceId'],
    'projectId': 'project',
    'name': 'Fixture',
    'path': 'fixture',
    'status': 'active',
  },
  'tab': {
    'id': 'native-pr-tab',
    'workspaceId': request['workspaceId'],
    'kind': 'gitDiff',
    'title': 'Pull request #7',
    'payload': {
      'gitDiffSource': 'pullRequest',
      'gitDiffScope': 'all',
      'gitDiffPullRequestNumber': request['number'],
      'gitDiffHostedReviewRetentionId': 'c' * 32,
      'gitDiffParentOid': 'd' * 40,
      'gitDiffCommitOid': request['headSha'],
    },
  },
};

Map<String, Object?> nativeDiffRequest(
  MobileHostedReviewList snapshot,
  MobileHostedReview review,
) => {
  'workspaceId': snapshot.workspaceId,
  'expectedRepository': snapshot.repository,
  'number': review.number,
  'baseSha': review.baseSha,
  'headSha': review.headSha,
  'kind': 'comparison',
};

final class _NativeDiffClient extends _Client
    implements MobileHostedReviewNativeDiffClient {
  bool supported = true;
  int opens = 0;
  final pending = Completer<MobileOpenedReviewDiff>();

  @override
  bool get supportsWorkspaceGitOpenHostedReviewDiff => supported;
  @override
  Future<MobileOpenedReviewDiff> openHostedReviewDiff(
    MobileHostedReviewList snapshot,
    MobileHostedReview review,
  ) {
    opens++;
    return pending.future;
  }
}

void nativeDiffTests() {
  test('native diff receipt proves selected PR, active workspace and saved tab identity', () {
    final snapshot = MobileHostedReviewList.parse(list(), 'ws');
    final review = snapshot.reviews.single;
    final receipt = nativeDiffReceipt(nativeDiffRequest(snapshot, review));
    final opened = MobileOpenedReviewDiff.parse(receipt, snapshot, review);
    expect(opened.tab.id, 'native-pr-tab');
    expect(opened.selection.baseCommit, 'd' * 40);
    expect(opened.selection.targetCommit, review.headSha);
    expect(opened.reused, isFalse);
    for (final altered in [
      {...receipt, 'repository': 'other/repo'},
      {...receipt, 'number': 8},
      {...receipt, 'baseSha': 'e' * 40},
      {...receipt, 'headSha': 'e' * 40},
      {
        ...receipt,
        'workspace': {
          ...receipt['workspace'] as Map<String, Object?>,
          'id': 'other',
        },
      },
      {
        ...receipt,
        'workspace': {
          ...receipt['workspace'] as Map<String, Object?>,
          'status': 'removed',
        },
      },
      {
        ...receipt,
        'tab': {
          ...receipt['tab'] as Map<String, Object?>,
          'workspaceId': 'other',
        },
      },
      {
        ...receipt,
        'tab': {...receipt['tab'] as Map<String, Object?>, 'kind': 'terminal'},
      },
      {...receipt, 'reused': 'true'},
    ]) {
      expect(
        () => MobileOpenedReviewDiff.parse(altered, snapshot, review),
        throwsFormatException,
      );
    }
  });

  testWidgets(
    'native PR open serializes taps and navigates to the durable shared tab',
    (tester) async {
      final client = _NativeDiffClient();
      final opened = <MobileOpenedReviewDiff>[];
      await tester.pumpWidget(
        MaterialApp(
          home: MobileHostedReviewBrowser(
            client: client,
            workspaceId: 'ws',
            onNativeDiffOpened: (value) async => opened.add(value),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('#7 Review title'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Open Native Diff'));
      await tester.pump();
      expect(client.opens, 1);
      expect(
        tester
            .widget<FilledButton>(
              find.widgetWithText(FilledButton, 'Opening Native Diff…'),
            )
            .onPressed,
        isNull,
      );
      expect(
        tester
            .widget<IconButton>(
              find.byWidgetPredicate(
                (w) => w is IconButton && w.tooltip == 'Refresh Pull Requests',
              ),
            )
            .onPressed,
        isNull,
      );
      final snapshot = MobileHostedReviewList.parse(list(), 'ws');
      final review = snapshot.reviews.single;
      client.pending.complete(
        MobileOpenedReviewDiff.parse(
          nativeDiffReceipt(nativeDiffRequest(snapshot, review)),
          snapshot,
          review,
        ),
      );
      await tester.pumpAndSettle();
      expect(opened.single.tab.id, 'native-pr-tab');
      expect(find.text('Open Native Diff'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('legacy Host keeps preview but hides native open', (
    tester,
  ) async {
    final client = _NativeDiffClient()..supported = false;
    await tester.pumpWidget(
      MaterialApp(
        home: MobileHostedReviewBrowser(
          client: client,
          workspaceId: 'ws',
          onNativeDiffOpened: (_) async {},
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('#7 Review title'));
    await tester.pumpAndSettle();
    expect(find.text('Open Native Diff'), findsNothing);
    expect(find.text('Changed Files'), findsOneWidget);
    expect(client.opens, 0);
  });

  testWidgets(
    'unconfirmed native open reports error without navigating or retrying',
    (tester) async {
      final client = _NativeDiffClient();
      var navigated = false;
      await tester.pumpWidget(
        MaterialApp(
          home: MobileHostedReviewBrowser(
            client: client,
            workspaceId: 'ws',
            onNativeDiffOpened: (_) async {
              navigated = true;
            },
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('#7 Review title'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Open Native Diff'));
      await tester.pump();
      client.pending.completeError(StateError('fixture unavailable'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Native diff not confirmed'), findsOneWidget);
      expect(client.opens, 1);
      expect(navigated, isFalse);
      expect(tester.takeException(), isNull);
    },
  );
}

Map<String, Object?> taskComment({
  String body = 'Summary\n- [ ] first\n- [X] second\n~~~\n- [ ] sample\n~~~',
  String revision = '2026-12-15T00:00:00Z',
  bool editable = true,
  bool truncated = false,
  String kind = 'conversation',
}) => {
  'id': '1',
  'kind': kind,
  'body': body,
  'bodyTruncated': truncated,
  'author': 'reviewer',
  'createdAt': '2026-12-14T01:00:00Z',
  'path': kind == 'inline' ? 'src/a.txt' : null,
  'line': kind == 'inline' ? 9 : null,
  'originalLine': null,
  'replyTo': null,
  'state': kind == 'review' ? 'COMMENTED' : null,
  'taskEditable': editable,
  'taskRevision': revision,
};

Map<String, Object?> taskReceipt(Map<String, Object?> request) => {
  'workspaceId': request['workspaceId'],
  'repository': request['expectedRepository'],
  'number': request['number'],
  'baseSha': request['baseSha'],
  'headSha': request['headSha'],
  'attemptId': request['attemptId'],
  'itemIndex': request['itemIndex'],
  'checked': request['checked'],
  'comment': taskComment(
    body: toggleReviewCommentTaskListItem(
      request['expectedBody'] as String,
      request['itemIndex'] as int,
    )!,
    revision: '2026-12-15T00:00:01Z',
    kind: request['category'] as String,
  ),
};

final class _TaskClient extends _Client
    implements MobileHostedReviewTaskClient {
  bool supported = true;
  bool editable = true;
  bool fail = false;
  int changes = 0;
  int reads = 0;
  String body = taskComment()['body'] as String;
  String revision = '2026-12-15T00:00:00Z';
  Completer<void>? gate;
  @override
  bool get supportsWorkspaceGitHostedReviewTask => supported;

  @override
  Future<MobileHostedReviewContent> hostedReviewContent(
    MobileHostedReviewList snapshot,
    MobileHostedReview review,
    MobileHostedReviewContentKind kind,
  ) async {
    final receipt = contentReceipt(kind);
    if (kind == MobileHostedReviewContentKind.comments) {
      reads++;
      final raw = receipt['content'] as Map<String, Object?>;
      raw['conversation'] = {
        'items': [
          taskComment(body: body, revision: revision, editable: editable),
        ],
        'limited': false,
      };
    }
    return MobileHostedReviewContent.parse(
      receipt,
      snapshot: snapshot,
      review: review,
      kind: kind,
    );
  }

  @override
  Future<MobileHostedReviewComment> toggleHostedReviewTask(
    MobileHostedReviewTaskSubmission submission,
  ) async {
    changes++;
    if (gate case final pending?) await pending.future;
    if (fail) throw StateError('Fixture transport failure');
    final value = submission.parseReceipt(taskReceipt(submission.toJson()));
    body = value.body;
    revision = value.taskRevision!;
    return value;
  }
}

void reviewTaskTests() {
  test('Classic task marker parity skips fenced examples and preserves Unicode and CRLF', () {
    const body =
        '字\r\n- [ ] first\r\n> 2. [X] second\n~~~rust\n- [ ] sample\n~~~~\n+ [x] third\n[ ] fourth\n[ ] \ntext [ ] no\n';
    final items = findReviewCommentTaskListItems(body);
    expect(items.map((i) => i.checked), [false, true, true, false]);
    expect(
      toggleReviewCommentTaskListItem(body, 0),
      body.replaceFirst('[ ] first', '[x] first'),
    );
    expect(
      toggleReviewCommentTaskListItem(body, 1),
      body.replaceFirst('[X] second', '[ ] second'),
    );
    expect(toggleReviewCommentTaskListItem(body, 4), isNull);
  });

  test('task update binds exact body, comment, revision and single marker', () {
    final snapshot = MobileHostedReviewList.parse(list(), 'ws');
    final review = snapshot.reviews.single;
    final comment = MobileHostedReviewComment.parse(
      taskComment(),
      'conversation',
    );
    final submission = MobileHostedReviewTaskSubmission(
      snapshot: snapshot,
      review: review,
      comment: comment,
      attemptId: 'a' * 32,
      itemIndex: 0,
      checked: true,
    );
    expect(submission.toJson()['expectedBody'], comment.body);
    expect(submission.toJson()['expectedRevision'], comment.taskRevision);
    expect(
      submission.changedBody,
      comment.body.replaceFirst('[ ] first', '[x] first'),
    );
    final receipt = taskReceipt(submission.toJson());
    expect(submission.parseReceipt(receipt).body, submission.changedBody);
    for (final altered in [
      {...receipt, 'attemptId': 'b' * 32},
      {...receipt, 'checked': false},
      {...receipt, 'itemIndex': 1},
      {
        ...receipt,
        'comment': {...receipt['comment'] as Map<String, Object?>, 'id': '2'},
      },
      {
        ...receipt,
        'comment': {
          ...receipt['comment'] as Map<String, Object?>,
          'body': 'Edited elsewhere',
        },
      },
    ]) {
      expect(() => submission.parseReceipt(altered), throwsFormatException);
    }
    for (final raw in [
      taskComment(editable: false),
      taskComment(truncated: true),
      taskComment(revision: ''),
    ]) {
      expect(
        () => MobileHostedReviewTaskSubmission(
          snapshot: snapshot,
          review: review,
          comment: MobileHostedReviewComment.parse(raw, 'conversation'),
          attemptId: 'a' * 32,
          itemIndex: 0,
          checked: true,
        ),
        throwsFormatException,
      );
    }
    expect(
      () => MobileHostedReviewTaskSubmission(
        snapshot: snapshot,
        review: review,
        comment: comment,
        attemptId: 'a' * 32,
        itemIndex: 1,
        checked: true,
      ),
      throwsFormatException,
    );
  });

  test(
    'task owner serializes updates and never overlays unrelated later edits',
    () async {
      final client = _TaskClient();
      final snapshot = MobileHostedReviewList.parse(list(), 'ws');
      final comment = MobileHostedReviewComment.parse(
        taskComment(),
        'conversation',
      );
      final owner = MobileHostedReviewTaskActions(
        client: client,
        snapshot: snapshot,
        review: snapshot.reviews.single,
      );
      client.gate = Completer<void>();
      final pending = owner.change(comment, 0, true);
      expect(owner.busy, isTrue);
      await expectLater(owner.change(comment, 0, true), throwsStateError);
      client.gate!.complete();
      final updated = await pending;
      expect(owner.mergeVisible([comment]).single.body, updated.body);
      final second = await owner.change(updated, 1, false);
      expect(owner.mergeVisible([comment]).single.body, second.body);
      final external = MobileHostedReviewComment.parse(
        taskComment(body: '- [ ] external edit'),
        'conversation',
      );
      expect(owner.mergeVisible([external]).single.body, external.body);
      client.fail = true;
      await expectLater(owner.change(second, 0, false), throwsStateError);
      expect(owner.needsRefresh, isTrue);
      expect(owner.canChange(second), isFalse);
      owner.discussionRefreshed();
      expect(owner.canChange(second), isTrue);
      expect(owner.mergeVisible([comment]).single.body, comment.body);
    },
  );

  testWidgets(
    'task checkboxes update the containing comment and do not expose code examples',
    (tester) async {
      final client = _TaskClient();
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
      final first = find.byKey(const ValueKey(('review-task', 0)));
      final second = find.byKey(const ValueKey(('review-task', 1)));
      expect(find.byType(Checkbox), findsNWidgets(2));
      expect(tester.widget<Checkbox>(first).value, isFalse);
      expect(tester.widget<Checkbox>(second).value, isTrue);
      await tester.ensureVisible(first);
      client.gate = Completer<void>();
      await tester.tap(first);
      await tester.pump();
      expect(client.changes, 1);
      expect(tester.widget<Checkbox>(first).onChanged, isNull);
      expect(tester.widget<Checkbox>(second).onChanged, isNull);
      client.gate!.complete();
      await tester.pumpAndSettle();
      expect(tester.widget<Checkbox>(first).value, isTrue);
      expect(tester.widget<Checkbox>(second).value, isTrue);
      expect(client.reads, 1);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'legacy or uneditable comment renders read-only task checkboxes',
    (tester) async {
      final client = _TaskClient()..supported = false;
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
      expect(find.byType(Checkbox), findsNWidgets(2));
      for (final checkbox in tester.widgetList<Checkbox>(
        find.byType(Checkbox),
      )) {
        expect(checkbox.onChanged, isNull);
      }
      expect(client.changes, 0);
    },
  );

  testWidgets('failed task mutation requires refresh without automatic retry', (
    tester,
  ) async {
    final client = _TaskClient()..fail = true;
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
    final first = find.byKey(const ValueKey(('review-task', 0)));
    await tester.ensureVisible(first);
    await tester.tap(first);
    await tester.pumpAndSettle();
    expect(client.changes, 1);
    expect(tester.widget<Checkbox>(first).value, isFalse);
    expect(tester.widget<Checkbox>(first).onChanged, isNull);
    await tester.tap(find.byTooltip('Refresh Pull Requests'));
    await tester.pumpAndSettle();
    expect(tester.widget<Checkbox>(first).onChanged, isNotNull);
    expect(client.reads, 2);
    expect(client.changes, 1);
  });
}

Map<String, Object?> bindingRecord(
  int number, {
  bool dismissed = false,
  String revision = '2026-12-15T00:00:00.000Z',
}) => {
  'workspaceId': 'ws',
  'provider': 'github',
  'number': number,
  'url': 'https://github.com/owner/repo/pull/$number',
  'dismissed': dismissed,
  'linkedAt': revision,
};
Map<String, Object?> bindingList({
  int? linked,
  int? detected,
  int? dismissed,
}) => {
  ...list(),
  'linkedNumber': linked,
  'detectedNumber': detected,
  'dismissedNumber': dismissed,
  'binding': linked != null
      ? bindingRecord(linked)
      : dismissed != null
      ? bindingRecord(dismissed, dismissed: true)
      : null,
};
Map<String, Object?> bindingReceipt(Map<String, Object?> request) => {
  'workspaceId': request['workspaceId'],
  'repository': request['expectedRepository'],
  'branch': request['expectedBranch'],
  'binding': bindingRecord(
    request['number'] as int,
    dismissed: request['dismiss'] as bool,
    revision: '2026-12-15T00:00:01.000Z',
  ),
};

final class _BindingClient extends _Client
    implements MobileHostedReviewBindingClient {
  final changes = StreamController<void>.broadcast();
  bool supported = true;
  bool fail = false;
  int reads = 0;
  final writes = <Map<String, Object?>>[];
  int? linked = 7, detected, dismissed;

  @override
  bool get supportsWorkspaceGitHostedReviewBinding => supported;
  @override
  Stream<void> get hostedReviewBindingChanges => changes.stream;
  @override
  Future<MobileHostedReviewList> hostedReviews(String workspaceId) async {
    reads++;
    return MobileHostedReviewList.parse(
      bindingList(linked: linked, detected: detected, dismissed: dismissed),
      workspaceId,
    );
  }

  @override
  Future<MobileHostedReviewBinding> setHostedReviewBinding(
    MobileHostedReviewBindingSubmission submission,
  ) async {
    writes.add(submission.toJson());
    if (fail) throw StateError('Fixture changed');
    final receipt = submission.parseReceipt(
      bindingReceipt(submission.toJson()),
    );
    if (receipt.dismissed) {
      linked = null;
      detected = null;
      dismissed = receipt.number;
    } else {
      linked = receipt.number;
      detected = null;
      dismissed = null;
    }
    changes.add(null);
    return receipt;
  }
}

void reviewBindingTests() {
  test('manual binding references accept only positive PR numbers and registered GitHub URLs', () {
    for (final input in [
      '7',
      '#7',
      ' 7 ',
      'https://github.com/Owner/Repo/pull/7',
      'https://github.com/owner/repo/pull/7/',
    ]) {
      expect(
        parseMobileHostedReviewReference(input, 'owner/repo'),
        7,
        reason: input,
      );
    }
    for (final input in [
      '0',
      '-7',
      '2147483648',
      'https://github.com/other/repo/pull/7',
      'https://github.com.evil.test/owner/repo/pull/7',
      'https://github.com/owner/repo/issues/7',
      '7 --repo other/repo',
    ]) {
      expect(
        parseMobileHostedReviewReference(input, 'owner/repo'),
        isNull,
        reason: input,
      );
    }
  });

  test('shared binding receipt validates full snapshot, repo, branch and dismissal identity', () {
    final snapshot = MobileHostedReviewList.parse(bindingList(linked: 7), 'ws');
    expect(snapshot.activeNumber, 7);
    expect(snapshot.bindingKnown, isTrue);
    final submission = MobileHostedReviewBindingSubmission(
      snapshot: snapshot,
      number: 7,
      dismiss: true,
    );
    expect(submission.toJson()['expectedBinding'], bindingRecord(7));
    final receipt = bindingReceipt(submission.toJson());
    expect(submission.parseReceipt(receipt).dismissed, isTrue);
    for (final altered in [
      {...receipt, 'workspaceId': 'other'},
      {...receipt, 'branch': 'other'},
      {...receipt, 'repository': 'other/repo'},
      {...receipt, 'binding': bindingRecord(8, dismissed: true)},
      {...receipt, 'binding': bindingRecord(7)},
    ]) {
      expect(() => submission.parseReceipt(altered), throwsFormatException);
    }
    expect(
      () => MobileHostedReviewBindingSubmission(
        snapshot: snapshot,
        number: 8,
        dismiss: true,
      ),
      throwsFormatException,
    );
    final old = MobileHostedReviewList.parse(list(), 'ws');
    expect(old.bindingKnown, isFalse);
    expect(
      () => MobileHostedReviewBindingSubmission(
        snapshot: old,
        number: 7,
        dismiss: false,
      ),
      throwsFormatException,
    );
    final auto = MobileHostedReviewList.parse(bindingList(detected: 8), 'ws');
    expect(auto.containsNumber(8), isTrue);
    expect(auto.activeNumber, 8);
    expect(
      MobileHostedReviewBindingSubmission(
        snapshot: auto,
        number: 8,
        dismiss: true,
      ).toJson()['expectedBinding'],
      isNull,
    );
    final dismissed = MobileHostedReviewList.parse(
      bindingList(detected: 8, dismissed: 7),
      'ws',
    );
    expect(dismissed.activeNumber, 8);
    expect(dismissed.dismissedNumber, 7);
    expect(
      () => MobileHostedReviewList.parse({
        ...bindingList(linked: 7),
        'linkedNumber': 8,
      }, 'ws'),
      throwsFormatException,
    );
  });

  testWidgets(
    'unlink preserves dismissal and manual PR URL outside the list can be linked',
    (tester) async {
      final client = _BindingClient();
      addTearDown(client.changes.close);
      await tester.pumpWidget(
        MaterialApp(
          home: MobileHostedReviewBrowser(client: client, workspaceId: 'ws'),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('#7 Review title'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Unlink Pull Request'));
      await tester.pumpAndSettle();
      expect(client.writes, isEmpty);
      await tester.tap(find.widgetWithText(FilledButton, 'Unlink'));
      await tester.pumpAndSettle();
      expect(client.writes.single['dismiss'], isTrue);
      expect(client.writes.single['expectedBinding'], bindingRecord(7));
      expect(find.textContaining('Dismissed for Workspace'), findsOneWidget);
      await tester.tap(find.text('Link Existing Pull Request'));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byType(TextField),
        'https://github.com/other/repo/pull/99',
      );
      await tester.pump();
      expect(
        tester
            .widget<FilledButton>(find.widgetWithText(FilledButton, 'Link'))
            .onPressed,
        isNull,
      );
      await tester.enterText(
        find.byType(TextField),
        'https://github.com/owner/repo/pull/99',
      );
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Link'));
      await tester.pumpAndSettle();
      expect(client.writes.last['number'], 99);
      expect(client.writes.last['dismiss'], isFalse);
      expect(find.text('Linked Pull Request #99'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    },
  );

  testWidgets(
    'desktop binding event refreshes list and invalidates stale detail actions',
    (tester) async {
      final client = _BindingClient()
        ..linked = null
        ..detected = 7;
      addTearDown(client.changes.close);
      await tester.pumpWidget(
        MaterialApp(
          home: MobileHostedReviewBrowser(client: client, workspaceId: 'ws'),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.textContaining('Auto-detected'), findsOneWidget);
      await tester.tap(find.text('#7 Review title'));
      await tester.pumpAndSettle();
      client.detected = null;
      client.linked = 9;
      client.changes.add(null);
      await tester.pumpAndSettle();
      expect(find.textContaining('binding changed'), findsOneWidget);
      expect(
        tester
            .widget<OutlinedButton>(
              find.widgetWithText(OutlinedButton, 'Unlink Pull Request'),
            )
            .onPressed,
        isNull,
      );
      await tester.tap(find.byTooltip('Refresh Pull Requests'));
      await tester.pumpAndSettle();
      expect(find.text('Linked Pull Request #9'), findsOneWidget);
      expect(client.writes, isEmpty);
      client.linked = 10;
      client.changes.add(null);
      await tester.pumpAndSettle();
      expect(find.text('Linked Pull Request #10'), findsOneWidget);
      await tester.pumpWidget(const SizedBox());
    },
  );

  testWidgets('older Host does not expose binding mutations', (tester) async {
    final client = _BindingClient()..supported = false;
    addTearDown(client.changes.close);
    await tester.pumpWidget(
      MaterialApp(
        home: MobileHostedReviewBrowser(client: client, workspaceId: 'ws'),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Link Existing Pull Request'), findsNothing);
    await tester.tap(find.text('#7 Review title'));
    await tester.pumpAndSettle();
    expect(find.text('Unlink Pull Request'), findsNothing);
    expect(client.writes, isEmpty);
    await tester.pumpWidget(const SizedBox());
  });
}
