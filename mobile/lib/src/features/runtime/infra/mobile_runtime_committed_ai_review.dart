part of 'mobile_runtime_client.dart';

mixin MobileRuntimeCommittedAiReviewRequests
    implements MobileCommittedAiReviewClient {
  Set<String> get runtimeCapabilities;

  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]);

  @override
  bool get supportsCommittedAiReviewPreparation => runtimeCapabilities.contains(
    mobileCommittedAiReviewPreparationCapability,
  );

  @override
  bool get supportsCommittedAiReview =>
      supportsCommittedAiReviewPreparation &&
      runtimeCapabilities.contains(mobileCommittedAiReviewCapability);

  bool get supportsWorkingTreeReadingDiff =>
      supportsCommittedAiReview &&
      runtimeCapabilities.contains(mobileWorkingTreeReadingDiffCapability);

  void _requireCommittedAiReview(String token) {
    if (!supportsCommittedAiReview) {
      throw UnsupportedError('Update the Host for AI review generation.');
    }
    if (!validMobileCommittedAiReviewToken(token)) {
      throw const FormatException('Invalid AI review request token.');
    }
  }

  @override
  Future<MobileCommittedAiReviewPreparation> prepareCommittedAiReview(
    MobileCommittedAiReviewSelection selection,
  ) async {
    if (!supportsCommittedAiReviewPreparation) {
      throw UnsupportedError('Update the Host for committed AI review.');
    }
    if (selection.workingTreeArea != null && !supportsWorkingTreeReadingDiff) {
      throw UnsupportedError('Update the Host for working-tree Reading Diff.');
    }
    return MobileCommittedAiReviewPreparation.parse(
      await requestMap(
        'mobile.workspaceGit.aiReviewPrepare',
        selection.toPayload(),
        const Duration(seconds: 30),
      ),
      selection,
    );
  }

  @override
  Future<MobileCommittedAiReviewResult> generateCommittedAiReview(
    MobileCommittedAiReviewPreparation preparation, {
    required String requestToken,
    required bool confirmed,
  }) async {
    _requireCommittedAiReview(requestToken);
    if (preparation.selection.workingTreeArea != null &&
        !supportsWorkingTreeReadingDiff) {
      throw UnsupportedError('Update the Host for working-tree Reading Diff.');
    }
    if (!confirmed) {
      throw const FormatException('Explicit AI review confirmation required.');
    }
    try {
      final result = await requestMap('mobile.workspaceGit.aiReviewGenerate', {
        'selection': preparation.selection.toPayload(),
        'reviewToken': preparation.reviewToken,
        'requestToken': requestToken,
        'confirmed': true,
      }, const Duration(seconds: 930));
      return MobileCommittedAiReviewResult.parse(
        result,
        preparation,
        requestToken,
      );
    } catch (_) {
      // A timeout/transport failure must not leave a still-connected Host
      // generating after the screen lost its request.
      try {
        await cancelCommittedAiReview(requestToken);
      } catch (_) {}
      rethrow;
    }
  }

  @override
  Future<MobileCommittedAiReviewProgress> committedAiReviewProgress(
    String requestToken,
  ) async {
    _requireCommittedAiReview(requestToken);
    return MobileCommittedAiReviewProgress.parse(
      await requestMap('mobile.workspaceGit.aiReviewProgress', {
        'requestToken': requestToken,
      }, const Duration(seconds: 5)),
      requestToken,
    );
  }

  @override
  Future<bool> cancelCommittedAiReview(String requestToken) async {
    _requireCommittedAiReview(requestToken);
    final result = await requestMap('mobile.workspaceGit.aiReviewCancel', {
      'requestToken': requestToken,
    }, const Duration(seconds: 5));
    if (result.length != 2 ||
        result['requestToken'] != requestToken ||
        result['canceled'] is! bool) {
      throw const FormatException('Invalid AI review cancellation receipt.');
    }
    return result['canceled'] as bool;
  }
}
