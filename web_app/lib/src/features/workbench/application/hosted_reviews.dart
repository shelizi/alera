import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'hosted_reviews.g.dart';

/// Open pull requests of the workspace's repository, as the Host sees them with
/// its own GitHub sign-in.
@Riverpod(retry: neverRetry)
Future<MobileHostedReviewList> hostedReviews(
  Ref ref,
  String runtimeId,
  String workspaceId,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  return client.hostedReviews(workspaceId);
}

@Riverpod(retry: neverRetry)
Future<MobileHostedReviewDetail> hostedReviewDetail(
  Ref ref,
  String runtimeId,
  String workspaceId,
  int number,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  final reviews = await ref.watch(
    hostedReviewsProvider(runtimeId, workspaceId).future,
  );
  return client.hostedReviewDetail(reviews, number);
}

/// The comments of a pull request, or what it changes.
@Riverpod(retry: neverRetry)
Future<MobileHostedReviewContent> hostedReviewContent(
  Ref ref,
  String runtimeId,
  String workspaceId,
  int number,
  MobileHostedReviewContentKind kind,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  final reviews = await ref.watch(
    hostedReviewsProvider(runtimeId, workspaceId).future,
  );
  final detail = await ref.watch(
    hostedReviewDetailProvider(runtimeId, workspaceId, number).future,
  );
  return client.hostedReviewContent(reviews, detail.review, kind);
}
