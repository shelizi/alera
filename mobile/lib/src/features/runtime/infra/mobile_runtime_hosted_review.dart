part of 'mobile_runtime_client.dart';

mixin MobileRuntimeHostedReviewRequests
    implements
        MobileHostedReviewClient,
        MobileHostedReviewCommentClient,
        MobileHostedReviewCommentPageClient {
  Set<String> get runtimeCapabilities;
  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]);

  @override
  bool get supportsWorkspaceGitHostedReview =>
      runtimeCapabilities.contains(mobileWorkspaceGitHostedReviewCapability);

  void _requireHostedReview() {
    if (!supportsWorkspaceGitHostedReview) {
      throw UnsupportedError('Update the Host for hosted reviews.');
    }
  }

  @override
  Future<MobileHostedReviewList> hostedReviews(String workspaceId) async {
    _requireHostedReview();
    final result = await requestMap('mobile.workspaceGit.hostedReviews', {
      'workspaceId': workspaceId,
    }, const Duration(seconds: 35));
    return MobileHostedReviewList.parse(result, workspaceId);
  }

  @override
  Future<MobileHostedReviewDetail> hostedReviewDetail(
    MobileHostedReviewList snapshot,
    int number,
  ) async {
    _requireHostedReview();
    if (number != snapshot.linkedNumber &&
        !snapshot.reviews.any((review) => review.number == number)) {
      throw const FormatException('Select a listed or linked review.');
    }
    final result = await requestMap('mobile.workspaceGit.hostedReviews', {
      'workspaceId': snapshot.workspaceId,
      'expectedRepository': snapshot.repository,
      'number': number,
    }, const Duration(seconds: 35));
    return MobileHostedReviewDetail.parse(
      result,
      workspaceId: snapshot.workspaceId,
      repository: snapshot.repository,
      number: number,
    );
  }

  @override
  bool get supportsWorkspaceGitHostedReviewContent =>
      supportsWorkspaceGitHostedReview &&
      runtimeCapabilities.contains(
        mobileWorkspaceGitHostedReviewContentCapability,
      );

  @override
  Future<MobileHostedReviewContent> hostedReviewContent(
    MobileHostedReviewList snapshot,
    MobileHostedReview review,
    MobileHostedReviewContentKind kind,
  ) async {
    if (!supportsWorkspaceGitHostedReviewContent) {
      throw UnsupportedError('Update the Host for review content.');
    }
    if (review.baseSha == null ||
        (review.number != snapshot.linkedNumber &&
            !snapshot.reviews.any((entry) => entry.number == review.number)) ||
        review.url !=
            'https://github.com/${snapshot.repository}/pull/${review.number}') {
      throw const FormatException('Refresh the selected pull request.');
    }
    final result = await requestMap('mobile.workspaceGit.hostedReviewContent', {
      'workspaceId': snapshot.workspaceId,
      'expectedRepository': snapshot.repository,
      'number': review.number,
      'baseSha': review.baseSha,
      'headSha': review.headSha,
      'kind': kind.name,
    }, const Duration(seconds: 90));
    return MobileHostedReviewContent.parse(
      result,
      snapshot: snapshot,
      review: review,
      kind: kind,
    );
  }

  @override
  bool get supportsWorkspaceGitHostedReviewComment =>
      supportsWorkspaceGitHostedReviewContent &&
      runtimeCapabilities.contains(
        mobileWorkspaceGitHostedReviewCommentCapability,
      );

  @override
  Future<MobileHostedReviewComment> submitHostedReviewComment(
    MobileHostedReviewCommentSubmission submission,
  ) async {
    if (!supportsWorkspaceGitHostedReviewComment) {
      throw UnsupportedError('Update the Host to submit review comments.');
    }
    final result = await requestMap(
      'mobile.workspaceGit.hostedReviewComment',
      submission.toJson(),
      const Duration(seconds: 90),
    );
    return submission.parseReceipt(result);
  }

  @override
  bool get supportsWorkspaceGitHostedReviewPaging =>
      supportsWorkspaceGitHostedReviewContent &&
      runtimeCapabilities.contains(
        mobileWorkspaceGitHostedReviewPagingCapability,
      );

  @override
  Future<MobileHostedReviewCommentPage> hostedReviewCommentPage(
    MobileHostedReviewList snapshot,
    MobileHostedReview review,
    MobileHostedReviewCommentCategory category,
    int page,
  ) async {
    if (!supportsWorkspaceGitHostedReviewPaging) {
      throw UnsupportedError('Update the Host for comment pagination.');
    }
    if (page < 2 ||
        page > mobileHostedReviewMaximumPage ||
        review.baseSha == null ||
        (review.number != snapshot.linkedNumber &&
            !snapshot.reviews.any((entry) => entry.number == review.number)) ||
        review.url !=
            'https://github.com/${snapshot.repository}/pull/${review.number}') {
      throw const FormatException('Refresh the selected pull request.');
    }
    final result = await requestMap(
      'mobile.workspaceGit.hostedReviewCommentPage',
      {
        'workspaceId': snapshot.workspaceId,
        'expectedRepository': snapshot.repository,
        'number': review.number,
        'baseSha': review.baseSha,
        'headSha': review.headSha,
        'category': category.name,
        'page': page,
      },
      const Duration(seconds: 90),
    );
    return MobileHostedReviewCommentPage.parse(
      result,
      snapshot: snapshot,
      review: review,
      category: category,
      page: page,
    );
  }
}
