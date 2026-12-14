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
  );
  final int number;
  final bool sameRepository;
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
  );
  final String workspaceId, repository;
  final String? branch;
  final List<MobileHostedReview> reviews;
  final bool limited;
  final int? linkedNumber;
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
    return MobileHostedReviewList._(
      workspaceId,
      repository,
      value['branch'] == null ? null : _string(value['branch'], 1024),
      List.unmodifiable(reviews),
      _bool(value['limited']),
      value['linkedNumber'] == null ? null : _number(value['linkedNumber']),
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
  Future<MobileHostedReviewList> hostedReviews(String workspaceId);
  Future<MobileHostedReviewDetail> hostedReviewDetail(
    MobileHostedReviewList snapshot,
    int number,
  );
}
