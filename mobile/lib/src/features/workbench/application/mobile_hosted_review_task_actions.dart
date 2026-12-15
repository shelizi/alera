import 'dart:math';

import 'package:alera_mobile/src/features/runtime/domain/mobile_hosted_review.dart';

String _newTaskAttemptId() {
  final random = Random.secure();
  return List.generate(
    16,
    (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
  ).join();
}

/// Serializes explicit checkbox updates and preserves the loaded discussion
/// depth. A failed/uncertain write requires a successful remote refresh.
final class MobileHostedReviewTaskActions {
  MobileHostedReviewTaskActions({
    required this.client,
    required this.snapshot,
    required this.review,
    String Function()? newAttemptId,
  }) : _newAttemptId = newAttemptId ?? _newTaskAttemptId;

  final MobileHostedReviewTaskClient client;
  final MobileHostedReviewList snapshot;
  final MobileHostedReview review;
  final String Function() _newAttemptId;
  final _updates =
      <
        (String, String),
        ({Set<(String, String?)> before, MobileHostedReviewComment receipt})
      >{};
  bool _busy = false;
  bool _needsRefresh = false;
  bool get busy => _busy;
  bool get needsRefresh => _needsRefresh;

  bool canChange(MobileHostedReviewComment comment) =>
      !_busy &&
      !_needsRefresh &&
      client.supportsWorkspaceGitHostedReviewTask &&
      comment.canEditTasks;

  (String, String?) _version(MobileHostedReviewComment comment) =>
      (comment.body, comment.taskRevision);

  Future<MobileHostedReviewComment> change(
    MobileHostedReviewComment comment,
    int index,
    bool checked,
  ) async {
    if (!canChange(comment)) {
      throw StateError('Refresh the discussion before changing this task.');
    }
    final submission = MobileHostedReviewTaskSubmission(
      snapshot: snapshot,
      review: review,
      comment: comment,
      attemptId: _newAttemptId(),
      itemIndex: index,
      checked: checked,
    );
    _busy = true;
    try {
      final receipt = await client.toggleHostedReviewTask(submission);
      final key = (comment.kind, comment.id);
      final previous = _updates[key];
      final before = <(String, String?)>{
        if (previous != null && _version(previous.receipt) == _version(comment))
          ...previous.before,
        _version(comment),
      };
      _updates[key] = (before: before, receipt: receipt);
      return receipt;
    } on Object {
      _needsRefresh = true;
      rethrow;
    } finally {
      _busy = false;
    }
  }

  void discussionRefreshed() {
    _updates.clear();
    _needsRefresh = false;
  }

  /// Never overwrite an unrelated later remote edit with a local receipt.
  List<MobileHostedReviewComment> mergeVisible(
    List<MobileHostedReviewComment> remote,
  ) => [
    for (final comment in remote)
      if (_updates[(comment.kind, comment.id)] case final update?)
        update.before.contains(_version(comment)) ? update.receipt : comment
      else
        comment,
  ];
}
