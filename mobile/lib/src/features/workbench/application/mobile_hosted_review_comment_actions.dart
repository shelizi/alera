import 'dart:math';

import 'package:alera_mobile/src/features/runtime/domain/mobile_hosted_review.dart';

String _newAttemptId() {
  final random = Random.secure();
  return List.generate(
    16,
    (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
  ).join();
}

/// Owns a single discussion's mutation lifecycle, independent of Flutter.
final class MobileHostedReviewCommentActions {
  MobileHostedReviewCommentActions({
    required this.client,
    required this.snapshot,
    required this.review,
    String Function()? newAttemptId,
  }) : _newId = newAttemptId ?? _newAttemptId;

  final MobileHostedReviewCommentClient client;
  final MobileHostedReviewList snapshot;
  final MobileHostedReview review;
  final String Function() _newId;
  final _confirmed = <MobileHostedReviewComment>[];
  bool _busy = false;
  MobileHostedReviewCommentSubmission? _unconfirmed;
  bool _refreshedAfterUnconfirmed = false;

  bool get busy => _busy;
  bool get canSubmit => !_busy && _unconfirmed == null;
  String? get unconfirmedDraft => _unconfirmed?.body;
  bool get canAcknowledge =>
      !_busy && _unconfirmed != null && _refreshedAfterUnconfirmed;

  Future<MobileHostedReviewComment> submit(
    String body, {
    MobileHostedReviewComment? parent,
  }) async {
    if (!canSubmit) {
      throw StateError('A comment submission is pending or unconfirmed.');
    }
    if (!client.supportsWorkspaceGitHostedReviewComment ||
        (parent != null &&
            (parent.kind != 'inline' || parent.replyTo != null))) {
      throw const FormatException('Select a root inline comment.');
    }
    final submission = MobileHostedReviewCommentSubmission(
      snapshot: snapshot,
      review: review,
      attemptId: _newId(),
      body: body,
      replyTo: parent?.id,
    );
    _busy = true;
    try {
      final receipt = await client.submitHostedReviewComment(submission);
      _confirmed.add(receipt);
      return receipt;
    } on Object {
      // The transport might have lost a successful response. Never resend it.
      _unconfirmed = submission;
      _refreshedAfterUnconfirmed = false;
      rethrow;
    } finally {
      _busy = false;
    }
  }

  void discussionRefreshed() {
    if (_unconfirmed != null) _refreshedAfterUnconfirmed = true;
  }

  void acknowledgeUnconfirmed() {
    if (!canAcknowledge) throw StateError('Refresh the discussion first.');
    _unconfirmed = null;
    _refreshedAfterUnconfirmed = false;
  }

  List<MobileHostedReviewComment> mergeVisible(
    List<MobileHostedReviewComment> remote,
  ) {
    final seen = <(String, String)>{
      for (final item in remote) (item.kind, item.id),
    };
    return [
      ...remote,
      for (final item in _confirmed)
        if (seen.add((item.kind, item.id))) item,
    ]..sort((a, b) => a.createdAt.compareTo(b.createdAt));
  }
}
