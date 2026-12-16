part of 'mobile_runtime_client.dart';

mixin MobileRuntimeHostedReviewRequests
    implements
        MobileHostedReviewClient,
        MobileHostedReviewCommentClient,
        MobileHostedReviewCommentPageClient,
        MobileHostedReviewNativeDiffClient,
        MobileHostedReviewTaskClient,
        MobileHostedReviewBindingClient {
  Set<String> get runtimeCapabilities;
  Stream<MobileRuntimeEvent> get events;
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
    }, const Duration(seconds: 65));
    return MobileHostedReviewList.parse(result, workspaceId);
  }

  @override
  Future<MobileHostedReviewDetail> hostedReviewDetail(
    MobileHostedReviewList snapshot,
    int number,
  ) async {
    _requireHostedReview();
    if (!snapshot.containsNumber(number)) {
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
        !snapshot.containsNumber(review.number) ||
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
        !snapshot.containsNumber(review.number) ||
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

  bool get supportsWorkspaceGitRetainedReviewDiff => runtimeCapabilities
      .contains(mobileWorkspaceGitRetainedReviewDiffCapability);

  Future<MobileWorkspaceGitComparison> compareRetainedReviewDiff(
    MobileRetainedReviewDiffSelection selection,
  ) async {
    if (!supportsWorkspaceGitRetainedReviewDiff) {
      throw UnsupportedError('Update the Host for saved pull request diffs.');
    }
    final value = await requestMap(
      'mobile.workspaceGit.retainedReviewDiff',
      selection.toJson(),
      const Duration(seconds: 60),
    );
    selection.checkReceipt(value);
    if (value['items'] is! List || value['truncated'] is! bool) {
      throw const FormatException('Invalid retained comparison.');
    }
    final result = MobileWorkspaceGitComparison.fromJson(value);
    if (result.items.length != (value['items'] as List).length ||
        result.items.length > 200 ||
        result.items.map((row) => row.relativePath).toSet().length !=
            result.items.length) {
      throw const FormatException('Invalid retained changed files.');
    }
    return result;
  }

  Future<MobileWorkspaceGitRevisionPatch> loadRetainedReviewPatch(
    MobileRetainedReviewDiffSelection selection, {
    required String relativePath,
    bool fullContext = false,
  }) async {
    if (!supportsWorkspaceGitRetainedReviewDiff) {
      throw UnsupportedError('Update the Host for saved pull request diffs.');
    }
    final value = await requestMap(
      'mobile.workspaceGit.retainedReviewDiff',
      selection.toJson(relativePath: relativePath, fullContext: fullContext),
      const Duration(seconds: 60),
    );
    selection.checkReceipt(value);
    if (value['relativePath'] != relativePath ||
        value['fullContext'] != fullContext ||
        value['patch'] is! String ||
        value['truncated'] is! bool) {
      throw const FormatException('Invalid retained review patch.');
    }
    return MobileWorkspaceGitRevisionPatch.fromJson(value);
  }

  @override
  bool get supportsWorkspaceGitOpenHostedReviewDiff =>
      supportsWorkspaceGitHostedReview &&
      supportsWorkspaceGitRetainedReviewDiff &&
      runtimeCapabilities.contains(
        mobileWorkspaceGitOpenHostedReviewDiffCapability,
      );

  @override
  Future<MobileOpenedReviewDiff> openHostedReviewDiff(
    MobileHostedReviewList snapshot,
    MobileHostedReview review,
  ) async {
    if (!supportsWorkspaceGitOpenHostedReviewDiff) {
      throw UnsupportedError(
        'Update the Host to open native pull request diffs.',
      );
    }
    if (review.baseSha == null ||
        !const {'open', 'draft'}.contains(review.state) ||
        !snapshot.containsNumber(review.number) ||
        review.url !=
            'https://github.com/${snapshot.repository}/pull/${review.number}') {
      throw const FormatException('Refresh the selected pull request.');
    }
    final value = await requestMap('mobile.workspaceGit.openHostedReviewDiff', {
      'workspaceId': snapshot.workspaceId,
      'expectedRepository': snapshot.repository,
      'number': review.number,
      'baseSha': review.baseSha,
      'headSha': review.headSha,
      'kind': 'comparison',
    }, const Duration(minutes: 5));
    return MobileOpenedReviewDiff.parse(value, snapshot, review);
  }

  @override
  bool get supportsWorkspaceGitHostedReviewTask =>
      supportsWorkspaceGitHostedReviewContent &&
      runtimeCapabilities.contains(
        mobileWorkspaceGitHostedReviewTaskCapability,
      );

  @override
  Future<MobileHostedReviewComment> toggleHostedReviewTask(
    MobileHostedReviewTaskSubmission submission,
  ) async {
    if (!supportsWorkspaceGitHostedReviewTask) {
      throw UnsupportedError('Update the Host for review task changes.');
    }
    final value = await requestMap(
      'mobile.workspaceGit.hostedReviewTask',
      submission.toJson(),
      const Duration(seconds: 120),
    );
    return submission.parseReceipt(value);
  }

  @override
  bool get supportsWorkspaceGitHostedReviewBinding =>
      supportsWorkspaceGitHostedReview &&
      runtimeCapabilities.contains(
        mobileWorkspaceGitHostedReviewBindingCapability,
      );

  @override
  Stream<void> get hostedReviewBindingChanges => events
      .where((event) => event.name == 'linkedReviewsChanged')
      .map<void>((_) {});

  @override
  Future<MobileHostedReviewBinding> setHostedReviewBinding(
    MobileHostedReviewBindingSubmission submission,
  ) async {
    if (!supportsWorkspaceGitHostedReviewBinding) {
      throw UnsupportedError('Update the Host for pull request binding.');
    }
    final value = await requestMap(
      'mobile.workspaceGit.hostedReviewBinding',
      submission.toJson(),
      const Duration(seconds: 65),
    );
    return submission.parseReceipt(value);
  }
}
