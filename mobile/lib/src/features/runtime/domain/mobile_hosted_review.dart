import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/review_comment_task_list.dart';

import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';

const mobileWorkspaceGitHostedReviewCapability =
    'mobileWorkspaceGitHostedReviewV1';

Never _invalid() => throw const FormatException('Invalid hosted review reply.');
String _string(Object? value, int max) {
  if (value is! String || value.length > max || value.contains('\u0000')) {
    _invalid();
  }
  return value;
}

int _number(Object? value) {
  if (value is! int || value < 1 || value > 2147483647) _invalid();
  return value;
}

bool _bool(Object? value) {
  if (value is! bool) _invalid();
  return value;
}

Map<String, Object?> _object(Object? value) {
  if (value is! Map<String, Object?>) _invalid();
  return value;
}

String _repository(Object? value) {
  final name = _string(value, 201);
  if (!RegExp(r'^[a-z0-9_.-]{1,100}/[a-z0-9_.-]{1,100}$').hasMatch(name) ||
      name.split('/').any((p) => p == '.' || p == '..')) {
    _invalid();
  }
  return name;
}

final class MobileHostedReview {
  const MobileHostedReview._(
    this.number,
    this.url,
    this.title,
    this.state,
    this.author,
    this.baseBranch,
    this.headBranch,
    this.headSha,
    this.mergeable,
    this.sameRepository,
    this.baseSha,
  );
  final int number;
  final bool sameRepository;
  final String? baseSha;
  final String url,
      title,
      state,
      author,
      baseBranch,
      headBranch,
      headSha,
      mergeable;
  factory MobileHostedReview.parse(Object? value, String repository) {
    final row = _object(value);
    final number = _number(row['number']);
    final url = _string(row['url'], 512);
    final state = _string(row['state'], 16);
    final sha = _string(row['headSha'], 40);
    final mergeable = _string(row['mergeable'], 16);
    if (url != 'https://github.com/$repository/pull/$number' ||
        !const {'open', 'draft', 'merged', 'closed'}.contains(state) ||
        !RegExp(r'^[0-9a-f]{40}$').hasMatch(sha) ||
        !const {'mergeable', 'conflicting', 'unknown'}.contains(mergeable)) {
      _invalid();
    }
    return MobileHostedReview._(
      number,
      url,
      _string(row['title'], 4096),
      state,
      _string(row['author'], 256),
      _string(row['baseBranch'], 1024),
      _string(row['headBranch'], 1024),
      sha,
      mergeable,
      _bool(row['sameRepository']),
      _optionalSha(row['baseSha']),
    );
  }
}

final class MobileHostedReviewList {
  const MobileHostedReviewList._(
    this.workspaceId,
    this.repository,
    this.branch,
    this.reviews,
    this.limited,
    this.linkedNumber,
    this.bindingKnown,
    this.binding,
    this.detectedNumber,
    this.dismissedNumber,
  );
  final String workspaceId, repository;
  final String? branch;
  final List<MobileHostedReview> reviews;
  final bool limited;
  final int? linkedNumber, detectedNumber, dismissedNumber;
  final bool bindingKnown;
  final MobileHostedReviewBinding? binding;
  int? get activeNumber => linkedNumber ?? detectedNumber;
  bool containsNumber(int number) =>
      number == linkedNumber ||
      number == detectedNumber ||
      number == dismissedNumber ||
      reviews.any((review) => review.number == number);
  factory MobileHostedReviewList.parse(
    Map<String, Object?> value,
    String workspaceId,
  ) {
    if (value['workspaceId'] != workspaceId) _invalid();
    final repository = _repository(value['repository']);
    final raw = value['reviews'];
    if (raw is! List || raw.length > 30) _invalid();
    final reviews = raw
        .map((v) => MobileHostedReview.parse(v, repository))
        .toList();
    if (reviews.map((r) => r.number).toSet().length != reviews.length ||
        reviews.any((r) => r.state != 'open' && r.state != 'draft')) {
      _invalid();
    }
    final bindingKnown = value.containsKey('binding');
    final binding = value['binding'] == null
        ? null
        : MobileHostedReviewBinding.parse(value['binding'], workspaceId);
    final linked = value['linkedNumber'] == null
        ? null
        : _number(value['linkedNumber']);
    final detected = value['detectedNumber'] == null
        ? null
        : _number(value['detectedNumber']);
    final dismissed = value['dismissedNumber'] == null
        ? null
        : _number(value['dismissedNumber']);
    if (bindingKnown &&
        linked !=
            (binding?.dismissed == false
                ? binding!.numberFor(repository)
                : null)) {
      _invalid();
    }
    if (linked != null && detected != null ||
        detected != null && detected == dismissed) {
      _invalid();
    }
    return MobileHostedReviewList._(
      workspaceId,
      repository,
      value['branch'] == null ? null : _string(value['branch'], 1024),
      List.unmodifiable(reviews),
      _bool(value['limited']),
      linked,
      bindingKnown,
      binding,
      detected,
      dismissed,
    );
  }
}

final class MobileHostedReviewCheck {
  const MobileHostedReviewCheck(this.name, this.status, this.conclusion);
  final String name, status, conclusion;
  factory MobileHostedReviewCheck.parse(Object? value) {
    final row = _object(value);
    return MobileHostedReviewCheck(
      _string(row['name'], 1024),
      _string(row['status'], 64),
      _string(row['conclusion'], 64),
    );
  }
  String get displayState => conclusion.isEmpty ? status : conclusion;
}

final class MobileHostedReviewDetail {
  const MobileHostedReviewDetail._(
    this.review,
    this.body,
    this.bodyTruncated,
    this.checks,
    this.checksTruncated,
  );
  final MobileHostedReview review;
  final String body;
  final bool bodyTruncated;
  final List<MobileHostedReviewCheck> checks;
  final bool checksTruncated;
  factory MobileHostedReviewDetail.parse(
    Map<String, Object?> value, {
    required String workspaceId,
    required String repository,
    required int number,
  }) {
    if (value['workspaceId'] != workspaceId ||
        _repository(value['repository']) != repository) {
      _invalid();
    }
    final raw = _object(value['review']);
    final review = MobileHostedReview.parse(raw, repository);
    final checks = raw['checks'];
    if (review.number != number || checks is! List || checks.length > 100) {
      _invalid();
    }
    return MobileHostedReviewDetail._(
      review,
      _string(raw['body'], 24000),
      _bool(raw['bodyTruncated']),
      List.unmodifiable(checks.map(MobileHostedReviewCheck.parse)),
      _bool(raw['checksTruncated']),
    );
  }
}

abstract interface class MobileHostedReviewClient {
  bool get supportsWorkspaceGitHostedReview;
  bool get supportsWorkspaceGitHostedReviewContent;
  Future<MobileHostedReviewContent> hostedReviewContent(
    MobileHostedReviewList snapshot,
    MobileHostedReview review,
    MobileHostedReviewContentKind kind,
  );
  Future<MobileHostedReviewList> hostedReviews(String workspaceId);
  Future<MobileHostedReviewDetail> hostedReviewDetail(
    MobileHostedReviewList snapshot,
    int number,
  );
}

/// Additional, independently negotiated read-only review content.
const mobileWorkspaceGitHostedReviewContentCapability =
    'mobileWorkspaceGitHostedReviewContentV1';

enum MobileHostedReviewContentKind { comments, comparison }

String? _optionalString(Object? value, int max) =>
    value == null ? null : _string(value, max);

String? _optionalSha(Object? value) {
  if (value == null) return null;
  final sha = _string(value, 40);
  if (!RegExp(r'^[0-9a-f]{40}$').hasMatch(sha)) _invalid();
  return sha;
}

String _id(Object? value) {
  final id = _string(value, 20);
  if (!RegExp(r'^[1-9][0-9]{0,19}$').hasMatch(id)) _invalid();
  return id;
}

final class MobileHostedReviewComment {
  const MobileHostedReviewComment._({
    required this.id,
    required this.kind,
    required this.body,
    required this.author,
    required this.createdAt,
    required this.bodyTruncated,
    this.path,
    this.line,
    this.originalLine,
    this.replyTo,
    this.state,
    this.taskRevision,
    this.taskEditable = false,
  });
  final String id, kind, body, author, createdAt;
  final String? taskRevision;
  final bool taskEditable;
  bool get canEditTasks =>
      taskEditable && !bodyTruncated && (taskRevision?.isNotEmpty ?? false);
  final bool bodyTruncated;
  final String? path, replyTo, state;
  final int? line, originalLine;

  /// A repository-relative current-file location, not an immutable review hunk.
  /// Never interpret an outdated original line as a current working-tree line.
  ({String relativePath, int? line})? get currentFileLocation {
    final value = path;
    if (kind != 'inline' ||
        value == null ||
        value.isEmpty ||
        value.length > 4096 ||
        value.contains('\\') ||
        value.contains(':') ||
        value.codeUnits.any((unit) => unit < 32 || unit == 127) ||
        value
            .split('/')
            .any(
              (part) =>
                  part.isEmpty ||
                  part == '.' ||
                  part == '..' ||
                  const {'.git', '.hg', '.svn'}.contains(part.toLowerCase()),
            )) {
      return null;
    }
    return (relativePath: value, line: line != null && line! > 0 ? line : null);
  }

  factory MobileHostedReviewComment.parse(Object? value, String kind) {
    final row = _object(value);
    if (row['kind'] != kind) _invalid();
    final path = _optionalString(row['path'], 4096);
    if ((kind == 'inline') != (path != null && path.isNotEmpty)) _invalid();
    return MobileHostedReviewComment._(
      id: _id(row['id']),
      kind: kind,
      body: _string(row['body'], 8192),
      author: _string(row['author'], 256),
      createdAt: _string(row['createdAt'], 64),
      bodyTruncated: _bool(row['bodyTruncated']),
      path: path,
      line: row['line'] == null ? null : _number(row['line']),
      originalLine: row['originalLine'] == null
          ? null
          : _number(row['originalLine']),
      replyTo: row['replyTo'] == null ? null : _id(row['replyTo']),
      state: _optionalString(row['state'], 64),
      taskRevision: _optionalString(row['taskRevision'], 64),
      taskEditable: row['taskEditable'] == null
          ? false
          : _bool(row['taskEditable']),
    );
  }
}

final class MobileHostedReviewFile {
  const MobileHostedReviewFile._(
    this.path,
    this.previousPath,
    this.status,
    this.additions,
    this.deletions,
    this.patch,
    this.truncated,
  );
  final String path, status;
  final String? previousPath, patch;
  final int additions, deletions;
  final bool truncated;

  factory MobileHostedReviewFile.parse(Object? value) {
    final row = _object(value);
    final path = _string(row['path'], 4096);
    if (path.isEmpty) _invalid();
    int count(Object? value) {
      if (value is! int || value < 0 || value > 2147483647) _invalid();
      return value;
    }

    return MobileHostedReviewFile._(
      path,
      _optionalString(row['previousPath'], 4096),
      _string(row['status'], 32),
      count(row['additions']),
      count(row['deletions']),
      _optionalString(row['patch'], 48 * 1024),
      _bool(row['truncated']),
    );
  }
}

final class MobileHostedReviewContent {
  const MobileHostedReviewContent._({
    required this.kind,
    required this.limited,
    this.comments = const [],
    this.moreCommentCategories = const {},
    this.files = const [],
    this.mergeBaseSha,
  });
  final MobileHostedReviewContentKind kind;
  final bool limited;
  final List<MobileHostedReviewComment> comments;
  final Set<MobileHostedReviewCommentCategory> moreCommentCategories;
  final List<MobileHostedReviewFile> files;
  final String? mergeBaseSha;

  factory MobileHostedReviewContent.parse(
    Map<String, Object?> value, {
    required MobileHostedReviewList snapshot,
    required MobileHostedReview review,
    required MobileHostedReviewContentKind kind,
  }) {
    if (review.baseSha == null ||
        value['workspaceId'] != snapshot.workspaceId ||
        value['repository'] != snapshot.repository ||
        value['number'] != review.number ||
        value['baseSha'] != review.baseSha ||
        value['headSha'] != review.headSha ||
        value['kind'] != kind.name) {
      _invalid();
    }
    final raw = _object(value['content']);
    if (kind == .comparison) {
      final files = raw['files'];
      final mergeBase = _optionalSha(raw['mergeBaseSha']);
      if (files is! List || files.length > 300 || mergeBase == null) _invalid();
      final rows = files.map(MobileHostedReviewFile.parse).toList();
      if (rows.map((f) => f.path).toSet().length != rows.length) _invalid();
      return MobileHostedReviewContent._(
        kind: kind,
        limited: _bool(raw['limited']),
        files: List.unmodifiable(rows),
        mergeBaseSha: mergeBase,
      );
    }
    final more = <MobileHostedReviewCommentCategory>{};
    final comments = <MobileHostedReviewComment>[];
    for (final (key, category) in const [
      ('conversation', 'conversation'),
      ('reviews', 'review'),
      ('inline', 'inline'),
    ]) {
      final group = _object(raw[key]);
      final items = group['items'];
      if (items is! List || items.length > 30) _invalid();
      final rows = items
          .map((row) => MobileHostedReviewComment.parse(row, category))
          .toList();
      if (rows.map((row) => row.id).toSet().length != rows.length) _invalid();
      if (_bool(group['limited'])) {
        more.add(MobileHostedReviewCommentCategory.values.byName(category));
      }
      comments.addAll(rows);
    }
    comments.sort((a, b) => a.createdAt.compareTo(b.createdAt));
    return MobileHostedReviewContent._(
      kind: kind,
      limited: more.isNotEmpty,
      comments: List.unmodifiable(comments),
      moreCommentCategories: Set.unmodifiable(more),
    );
  }
}

const mobileWorkspaceGitHostedReviewCommentCapability =
    'mobileWorkspaceGitHostedReviewCommentV1';

/// An explicit, one-time submission pinned to a selected PR.
final class MobileHostedReviewCommentSubmission {
  MobileHostedReviewCommentSubmission({
    required this.snapshot,
    required this.review,
    required this.attemptId,
    required String body,
    this.replyTo,
  }) : body = body.replaceAll('\r\n', '\n').replaceAll('\r', '\n') {
    if (review.baseSha == null ||
        !const {'open', 'draft'}.contains(review.state) ||
        !snapshot.containsNumber(review.number) ||
        review.url !=
            'https://github.com/${snapshot.repository}/pull/${review.number}' ||
        !RegExp(r'^[a-f0-9]{32}$').hasMatch(attemptId) ||
        this.body.trim().isEmpty ||
        utf8.encode(this.body).length > 8192 ||
        this.body.contains('\u0000') ||
        (replyTo != null && _id(replyTo) != replyTo)) {
      throw const FormatException('Invalid review comment submission.');
    }
  }

  final MobileHostedReviewList snapshot;
  final MobileHostedReview review;
  final String attemptId, body;
  final String? replyTo;

  Map<String, Object?> toJson() => {
    'workspaceId': snapshot.workspaceId,
    'expectedRepository': snapshot.repository,
    'number': review.number,
    'baseSha': review.baseSha,
    'headSha': review.headSha,
    'attemptId': attemptId,
    'body': body,
    'replyTo': replyTo,
  };

  MobileHostedReviewComment parseReceipt(Map<String, Object?> value) {
    if (value['workspaceId'] != snapshot.workspaceId ||
        value['repository'] != snapshot.repository ||
        value['number'] != review.number ||
        value['baseSha'] != review.baseSha ||
        value['headSha'] != review.headSha ||
        value['attemptId'] != attemptId) {
      _invalid();
    }
    final comment = MobileHostedReviewComment.parse(
      value['comment'],
      replyTo == null ? 'conversation' : 'inline',
    );
    if (comment.bodyTruncated ||
        comment.body != body ||
        comment.replyTo != replyTo) {
      _invalid();
    }
    return comment;
  }
}

abstract interface class MobileHostedReviewCommentClient {
  bool get supportsWorkspaceGitHostedReviewComment;
  Future<MobileHostedReviewComment> submitHostedReviewComment(
    MobileHostedReviewCommentSubmission submission,
  );
}

const mobileWorkspaceGitHostedReviewPagingCapability =
    'mobileWorkspaceGitHostedReviewPagingV1';
const mobileHostedReviewMaximumPage = 50;

enum MobileHostedReviewCommentCategory {
  conversation,
  review,
  inline;

  String get label => switch (this) {
    conversation => 'Conversation',
    review => 'Reviews',
    inline => 'Inline',
  };
}

final class MobileHostedReviewCommentPage {
  const MobileHostedReviewCommentPage._({
    required this.category,
    required this.page,
    required this.items,
    required this.hasMore,
    required this.capped,
  });
  final MobileHostedReviewCommentCategory category;
  final int page;
  final List<MobileHostedReviewComment> items;
  final bool hasMore, capped;

  factory MobileHostedReviewCommentPage.parse(
    Map<String, Object?> value, {
    required MobileHostedReviewList snapshot,
    required MobileHostedReview review,
    required MobileHostedReviewCommentCategory category,
    required int page,
  }) {
    if (page < 2 ||
        page > mobileHostedReviewMaximumPage ||
        review.baseSha == null ||
        value['workspaceId'] != snapshot.workspaceId ||
        value['repository'] != snapshot.repository ||
        value['number'] != review.number ||
        value['baseSha'] != review.baseSha ||
        value['headSha'] != review.headSha ||
        value['category'] != category.name ||
        value['page'] != page) {
      _invalid();
    }
    final raw = value['items'];
    if (raw is! List || raw.length > 30) _invalid();
    final items = raw
        .map((row) => MobileHostedReviewComment.parse(row, category.name))
        .toList();
    if (items.map((row) => row.id).toSet().length != items.length) _invalid();
    final hasMore = _bool(value['hasMore']);
    final capped = _bool(value['capped']);
    if (hasMore !=
            (items.length == 30 && page < mobileHostedReviewMaximumPage) ||
        capped !=
            (items.length == 30 && page == mobileHostedReviewMaximumPage)) {
      _invalid();
    }
    return MobileHostedReviewCommentPage._(
      category: category,
      page: page,
      items: List.unmodifiable(items),
      hasMore: hasMore,
      capped: capped,
    );
  }
}

abstract interface class MobileHostedReviewCommentPageClient {
  bool get supportsWorkspaceGitHostedReviewPaging;
  Future<MobileHostedReviewCommentPage> hostedReviewCommentPage(
    MobileHostedReviewList snapshot,
    MobileHostedReview review,
    MobileHostedReviewCommentCategory category,
    int page,
  );
}

const mobileWorkspaceGitRetainedReviewDiffCapability =
    'mobileWorkspaceGitRetainedReviewDiffV1';

/// Exact identity of an existing Classic retained PR diff tab. The Host
/// independently resolves this tab and its persistent Git references.
final class MobileRetainedReviewDiffSelection {
  const MobileRetainedReviewDiffSelection._({
    required this.workspaceId,
    required this.tabId,
    required this.number,
    required this.retentionId,
    required this.baseCommit,
    required this.targetCommit,
  });
  final String workspaceId, tabId, retentionId, baseCommit, targetCommit;
  final int number;

  Object get identity =>
      (workspaceId, tabId, number, retentionId, baseCommit, targetCommit);

  static MobileRetainedReviewDiffSelection? fromTab({
    required String workspaceId,
    required String tabId,
    required Map<String, Object?> payload,
  }) {
    final number = payload['gitDiffPullRequestNumber'];
    final retention = payload['gitDiffHostedReviewRetentionId'];
    final base = payload['gitDiffParentOid'];
    final target = payload['gitDiffCommitOid'];
    final root = payload['gitDiffRoot'];
    bool hex(Object? value, int length) =>
        value is String &&
        value.length == length &&
        !RegExp(r'[^0-9a-f]').hasMatch(value);
    if (workspaceId.isEmpty ||
        tabId.isEmpty ||
        number is! int ||
        number < 1 ||
        payload['gitDiffSource'] != 'pullRequest' ||
        payload['gitDiffScope'] != 'all' ||
        (root != null && root != '' && root != '.') ||
        payload['filePath'] != null ||
        !hex(retention, 32) ||
        !hex(base, 40) ||
        !hex(target, 40)) {
      return null;
    }
    return MobileRetainedReviewDiffSelection._(
      workspaceId: workspaceId,
      tabId: tabId,
      number: number,
      retentionId: retention as String,
      baseCommit: base as String,
      targetCommit: target as String,
    );
  }

  Map<String, Object?> toJson({
    String? relativePath,
    bool fullContext = false,
  }) => {
    'workspaceId': workspaceId,
    'tabId': tabId,
    'number': number,
    'retentionId': retentionId,
    'baseCommit': baseCommit,
    'targetCommit': targetCommit,
    'relativePath': ?relativePath,
    if (relativePath != null) 'fullContext': fullContext,
  };

  void checkReceipt(Map<String, Object?> value) {
    if (value['workspaceId'] != workspaceId ||
        value['tabId'] != tabId ||
        value['number'] != number ||
        value['retentionId'] != retentionId ||
        value['baseCommit'] != baseCommit ||
        value['targetCommit'] != targetCommit ||
        value['includeBranches'] != false ||
        value['selectedTag'] != null) {
      throw const FormatException(
        'Saved pull request comparison identity changed.',
      );
    }
  }
}

const mobileWorkspaceGitOpenHostedReviewDiffCapability =
    'mobileWorkspaceGitOpenHostedReviewDiffV1';

/// A durable, shared workspace tab, not a local provider patch preview.
final class MobileOpenedReviewDiff {
  const MobileOpenedReviewDiff._(
    this.workspace,
    this.tab,
    this.selection,
    this.reused,
  );
  final WorkspaceSummary workspace;
  final WorkspaceTabSummary tab;
  final MobileRetainedReviewDiffSelection selection;
  final bool reused;

  factory MobileOpenedReviewDiff.parse(
    Map<String, Object?> value,
    MobileHostedReviewList snapshot,
    MobileHostedReview review,
  ) {
    if (value['repository'] != snapshot.repository ||
        value['number'] != review.number ||
        value['baseSha'] != review.baseSha ||
        value['headSha'] != review.headSha ||
        value['reused'] is! bool) {
      _invalid();
    }
    final workspace = WorkspaceSummary.fromJson(_object(value['workspace']));
    final tab = WorkspaceTabSummary.fromJson(_object(value['tab']));
    final selection = MobileRetainedReviewDiffSelection.fromTab(
      workspaceId: workspace.id,
      tabId: tab.id,
      payload: tab.payload,
    );
    if (workspace.id != snapshot.workspaceId ||
        workspace.status != 'active' ||
        workspace.isArchived ||
        tab.workspaceId != workspace.id ||
        tab.kind != 'gitDiff' ||
        selection == null ||
        selection.number != review.number ||
        selection.targetCommit != review.headSha) {
      _invalid();
    }
    return MobileOpenedReviewDiff._(
      workspace,
      tab,
      selection,
      value['reused'] as bool,
    );
  }
}

abstract interface class MobileHostedReviewNativeDiffClient {
  bool get supportsWorkspaceGitOpenHostedReviewDiff;
  Future<MobileOpenedReviewDiff> openHostedReviewDiff(
    MobileHostedReviewList snapshot,
    MobileHostedReview review,
  );
}

const mobileWorkspaceGitHostedReviewTaskCapability =
    'mobileWorkspaceGitHostedReviewTaskV1';

/// An exact, single-marker change. The Host computes the replacement itself.
final class MobileHostedReviewTaskSubmission {
  MobileHostedReviewTaskSubmission({
    required this.snapshot,
    required this.review,
    required this.comment,
    required this.attemptId,
    required this.itemIndex,
    required this.checked,
  }) {
    if (review.baseSha == null ||
        !const {'open', 'draft'}.contains(review.state) ||
        !snapshot.containsNumber(review.number) ||
        review.url !=
            'https://github.com/${snapshot.repository}/pull/${review.number}' ||
        !RegExp(r'^[a-f0-9]{32}$').hasMatch(attemptId) ||
        !comment.canEditTasks ||
        !const {'conversation', 'review', 'inline'}.contains(comment.kind) ||
        utf8.encode(comment.body).length > 8192) {
      throw const FormatException('Invalid review task selection.');
    }
    final items = findReviewCommentTaskListItems(comment.body);
    if (itemIndex < 0 ||
        itemIndex >= items.length ||
        items[itemIndex].checked == checked) {
      throw const FormatException('Refresh the selected task.');
    }
    changedBody = toggleReviewCommentTaskListItem(comment.body, itemIndex)!;
  }

  final MobileHostedReviewList snapshot;
  final MobileHostedReview review;
  final MobileHostedReviewComment comment;
  final String attemptId;
  final int itemIndex;
  final bool checked;
  late final String changedBody;

  Map<String, Object?> toJson() => {
    'workspaceId': snapshot.workspaceId,
    'expectedRepository': snapshot.repository,
    'number': review.number,
    'baseSha': review.baseSha,
    'headSha': review.headSha,
    'attemptId': attemptId,
    'category': comment.kind,
    'commentId': comment.id,
    'expectedBody': comment.body,
    'expectedRevision': comment.taskRevision,
    'itemIndex': itemIndex,
    'checked': checked,
  };

  MobileHostedReviewComment parseReceipt(Map<String, Object?> value) {
    if (value['workspaceId'] != snapshot.workspaceId ||
        value['repository'] != snapshot.repository ||
        value['number'] != review.number ||
        value['baseSha'] != review.baseSha ||
        value['headSha'] != review.headSha ||
        value['attemptId'] != attemptId ||
        value['itemIndex'] != itemIndex ||
        value['checked'] != checked) {
      _invalid();
    }
    final updated = MobileHostedReviewComment.parse(
      value['comment'],
      comment.kind,
    );
    if (updated.id != comment.id ||
        updated.bodyTruncated ||
        updated.body != changedBody ||
        !updated.canEditTasks ||
        updated.author != comment.author ||
        updated.createdAt != comment.createdAt ||
        updated.path != comment.path ||
        updated.replyTo != comment.replyTo) {
      _invalid();
    }
    return updated;
  }
}

abstract interface class MobileHostedReviewTaskClient {
  bool get supportsWorkspaceGitHostedReviewTask;
  Future<MobileHostedReviewComment> toggleHostedReviewTask(
    MobileHostedReviewTaskSubmission submission,
  );
}

const mobileWorkspaceGitHostedReviewBindingCapability =
    'mobileWorkspaceGitHostedReviewBindingV1';

/// Exact shared Classic LinkedReview record, including its persisted revision.
/// Keep the timestamp as received so the Host can compare the original row.
final class MobileHostedReviewBinding {
  MobileHostedReviewBinding._(this.record);
  final Map<String, Object?> record;
  bool get dismissed => record['dismissed'] as bool;
  int? get number => record['number'] as int?;
  String? get provider => record['provider'] as String?;
  String? get url => record['url'] as String?;

  factory MobileHostedReviewBinding.parse(Object? value, String workspaceId) {
    final raw = _object(value);
    if (raw['workspaceId'] != workspaceId ||
        DateTime.tryParse(_string(raw['linkedAt'], 64)) == null) {
      _invalid();
    }
    _bool(raw['dismissed']);
    _optionalString(raw['provider'], 64);
    _optionalString(raw['url'], 2048);
    if (raw['number'] != null) _number(raw['number']);
    return MobileHostedReviewBinding._(
      Map.unmodifiable({
        'workspaceId': workspaceId,
        'dismissed': raw['dismissed'],
        'provider': raw['provider'],
        'number': raw['number'],
        'url': raw['url'],
        'linkedAt': raw['linkedAt'],
      }),
    );
  }

  int? numberFor(String repository) =>
      provider == 'github' &&
          number != null &&
          url?.toLowerCase() == 'https://github.com/$repository/pull/$number'
      ? number
      : null;
}

/// Accept the same useful number / URL input as Classic, restricted to the
/// currently registered GitHub repository.
int? parseMobileHostedReviewReference(String input, String repository) {
  final text = input.trim();
  final direct = RegExp(r'^#?([1-9][0-9]{0,9})$').firstMatch(text);
  final url = RegExp(
    r'^https://github\.com/([a-z0-9_.-]+/[a-z0-9_.-]+)/pull/([1-9][0-9]{0,9})/?$',
    caseSensitive: false,
  ).firstMatch(text);
  final number = int.tryParse(
    direct?.group(1) ??
        (url?.group(1)?.toLowerCase() == repository ? url!.group(2)! : ''),
  );
  return number != null && number <= 2147483647 ? number : null;
}

final class MobileHostedReviewBindingSubmission {
  MobileHostedReviewBindingSubmission({
    required this.snapshot,
    required this.number,
    required this.dismiss,
  }) {
    if (!snapshot.bindingKnown ||
        number < 1 ||
        number > 2147483647 ||
        (dismiss && snapshot.activeNumber != number)) {
      throw const FormatException('Refresh the linked pull request.');
    }
  }
  final MobileHostedReviewList snapshot;
  final int number;
  final bool dismiss;
  Map<String, Object?> toJson() => {
    'workspaceId': snapshot.workspaceId,
    'expectedRepository': snapshot.repository,
    'expectedBranch': snapshot.branch,
    'expectedBinding': snapshot.binding?.record,
    'number': number,
    'dismiss': dismiss,
  };
  MobileHostedReviewBinding parseReceipt(Map<String, Object?> value) {
    if (value['workspaceId'] != snapshot.workspaceId ||
        value['repository'] != snapshot.repository ||
        value['branch'] != snapshot.branch) {
      _invalid();
    }
    final binding = MobileHostedReviewBinding.parse(
      value['binding'],
      snapshot.workspaceId,
    );
    if (binding.dismissed != dismiss ||
        binding.numberFor(snapshot.repository) != number) {
      _invalid();
    }
    return binding;
  }
}

abstract interface class MobileHostedReviewBindingClient {
  bool get supportsWorkspaceGitHostedReviewBinding;
  Stream<void> get hostedReviewBindingChanges;
  Future<MobileHostedReviewBinding> setHostedReviewBinding(
    MobileHostedReviewBindingSubmission submission,
  );
}
