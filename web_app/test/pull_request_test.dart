import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/hosted_reviews.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/changed_file_tree.dart';
import 'package:alera_web/src/features/workbench/presentation/review_changes_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/review_discussion.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

final _head = 'a' * 40;
final _base = 'b' * 40;

final _reviews = MobileHostedReviewList.parse({
  'workspaceId': 'workspace',
  'repository': 'someone/project',
  'branch': 'topic',
  'limited': false,
  'reviews': [
    {
      'number': 7,
      'url': 'https://github.com/someone/project/pull/7',
      'title': 'A change',
      'state': 'open',
      'author': 'someone',
      'baseBranch': 'main',
      'headBranch': 'topic',
      'headSha': _head,
      'baseSha': _base,
      'mergeable': 'mergeable',
      'sameRepository': true,
    },
  ],
}, 'workspace');

MobileHostedReviewContent _content(
  MobileHostedReviewContentKind kind,
  Map<String, Object?> content,
) => .parse(
  {
    'workspaceId': 'workspace',
    'repository': 'someone/project',
    'number': 7,
    'baseSha': _base,
    'headSha': _head,
    'kind': kind.name,
    'content': content,
  },
  snapshot: _reviews,
  review: _reviews.reviews.single,
  kind: kind,
);

class _Layouts implements WorkbenchLayoutStore {
  @override
  String? read() => null;
  @override
  void write(String? layout) {}
}

class _Client extends Fake implements MobileRuntimeClient {
  final sent = <MobileHostedReviewCommentSubmission>[];
  bool fails = false;

  @override
  bool get supportsWorkspaceGitFullContext => false;

  @override
  bool get supportsWorkspaceGitHostedReviewComment => true;
  @override
  bool get supportsWorkspaceGitHostedReviewPaging => true;

  @override
  Future<MobileHostedReviewComment> submitHostedReviewComment(
    MobileHostedReviewCommentSubmission submission,
  ) async {
    sent.add(submission);
    if (fails) throw StateError('The answer was lost.');
    return _comments.comments.first;
  }
}

final _comments = _content(.comments, {
  'conversation': {'items': const <Object?>[], 'limited': false},
  'reviews': {'items': const <Object?>[], 'limited': false},
  'inline': {
    'items': [
      {
        'id': '11',
        'kind': 'inline',
        'body': 'Please rename this.',
        'author': 'reviewer',
        'createdAt': '2026-12-28T01:00:00Z',
        'bodyTruncated': false,
        'path': 'lib/a.dart',
        'line': 12,
      },
    ],
    'limited': false,
  },
});

void main() {
  testWidgets('a pull request shows its files and the changes of one', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1200, 700));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final changes = _content(.comparison, {
      'mergeBaseSha': _base,
      'limited': false,
      'files': [
        for (final (path, status, patch) in [
          ('lib/a.dart', 'modified', '@@ -1 +1 @@\n-before\n+after'),
          ('logo.png', 'removed', null),
        ])
          {
            'path': path,
            'status': status,
            'additions': 1,
            'deletions': 1,
            'patch': patch,
            'truncated': false,
          },
      ],
    });
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          workbenchLayoutStoreProvider.overrideWithValue(_Layouts()),
          hostConnectionProvider.overrideWithBuild((_, _) async => _Client()),
          hostedReviewContentProvider.overrideWith((_, _) async => changes),
        ],
        child: MaterialApp(
          home: Scaffold(
            body: ReviewChangesPane(
              runtimeId: 'host',
              workspaceId: 'workspace',
              document: const .changesOfReview(7),
              onOpen: (_) {},
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byType(ChangedFileTree), findsOneWidget);
    expect(find.textContaining('after', findRichText: true), findsWidgets);
    await tester.tap(find.text('logo.png'));
    await tester.pumpAndSettle();
    expect(find.textContaining('It may be binary'), findsOneWidget);
  });

  testWidgets('a comment is sent once, also after a lost answer', (
    tester,
  ) async {
    final client = _Client()..fails = true;
    final opened = <WorkbenchDocument>[];
    var changed = 0;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: ReviewDiscussion(
              client: client,
              reviews: _reviews,
              review: _reviews.reviews.single,
              content: _comments,
              onOpen: opened.add,
              onChanged: () => changed++,
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('lib/a.dart:12'));
    expect((opened.single.path, opened.single.line), ('lib/a.dart', 12));

    await tester.tap(find.byTooltip('Reply'));
    await tester.enterText(find.byType(TextField), 'Done');
    await tester.pump();
    final send = find.widgetWithText(FilledButton, 'Comment on GitHub');
    await tester.tap(send);
    await tester.pumpAndSettle();
    expect(changed, 0);
    client.fails = false;
    await tester.ensureVisible(send);
    await tester.tap(send);
    await tester.pumpAndSettle();
    expect(changed, 1);
    expect(client.sent, hasLength(2));
    expect(client.sent.first.attemptId, client.sent.last.attemptId);
    expect(client.sent.last.replyTo, '11');
    expect(find.text('Done'), findsNothing);
  });
}
