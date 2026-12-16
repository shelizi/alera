part of 'mobile_runtime_client.dart';

mixin MobileRuntimeGitPartialStageRequests
    implements MobileGitPartialStageClient {
  Set<String> get runtimeCapabilities;
  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]);

  @override
  bool get supportsWorkspaceGitPartialStage =>
      runtimeCapabilities.contains(mobileWorkspaceGitPartialStageCapability);

  @override
  Future<MobileGitPartialStageReview> reviewPartialStage(
    MobileGitPartialStageSelection selection,
  ) async {
    if (!supportsWorkspaceGitPartialStage) {
      throw UnsupportedError('Update the Host for partial Git staging.');
    }
    final value = await requestMap('mobile.workspaceGit.partialStageReview', {
      'selection': selection.toJson(),
    }, const Duration(seconds: 30));
    return MobileGitPartialStageReview.parse(value, selection);
  }

  @override
  Future<String> applyPartialStage(
    MobileGitPartialStageReview review, {
    required bool confirmed,
  }) async {
    if (!supportsWorkspaceGitPartialStage) {
      throw UnsupportedError('Update the Host for partial Git staging.');
    }
    if (!confirmed) {
      throw const FormatException(
        'Explicit partial staging confirmation required.',
      );
    }
    final result = await requestMap('mobile.workspaceGit.partialStageApply', {
      'selection': review.selection.toJson(),
      'expectedToken': review.token,
      'confirmed': true,
    }, const Duration(seconds: 30));
    return review.validateApplied(result);
  }
}
