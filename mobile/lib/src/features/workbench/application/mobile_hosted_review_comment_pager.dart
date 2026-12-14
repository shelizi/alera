import 'package:alera_mobile/src/features/runtime/domain/mobile_hosted_review.dart';

/// Owns page cursors and deduplication for one discussion snapshot.
/// Replacing this owner on refresh retires all old in-flight page results.
final class MobileHostedReviewCommentPager {
  MobileHostedReviewCommentPager({
    required this.client,
    required this.snapshot,
    required this.review,
    required MobileHostedReviewContent initial,
  }) : _next = {
         for (final category in initial.moreCommentCategories) category: 2,
       },
       _rows = {
         for (final item in initial.comments) (item.kind, item.id): item,
       };

  final MobileHostedReviewCommentPageClient client;
  final MobileHostedReviewList snapshot;
  final MobileHostedReview review;
  final Map<MobileHostedReviewCommentCategory, int> _next;
  final Map<(String, String), MobileHostedReviewComment> _rows;
  final _busy = <MobileHostedReviewCommentCategory>{};
  final _errors = <MobileHostedReviewCommentCategory>{};
  final _capped = <MobileHostedReviewCommentCategory>{};

  bool get busy => _busy.isNotEmpty;
  bool get capped => _capped.isNotEmpty;
  Set<MobileHostedReviewCommentCategory> get failed =>
      Set.unmodifiable(_errors);

  bool hasMore(MobileHostedReviewCommentCategory? category) =>
      category == null ? _next.isNotEmpty : _next.containsKey(category);

  int? nextPage(MobileHostedReviewCommentCategory category) => _next[category];

  List<MobileHostedReviewComment> get comments =>
      _rows.values.toList()..sort(compareHostedReviewComments);

  /// Requests each selected category independently. Successful pages are kept
  /// even when another category fails. A failed cursor remains retryable.
  Future<void> loadMore(
    MobileHostedReviewCommentCategory? category, {
    required void Function(Object error, StackTrace stack) onError,
  }) async {
    if (!client.supportsWorkspaceGitHostedReviewPaging || busy) return;
    final targets = _next.keys
        .where((key) => category == null || key == category)
        .toList();
    await Future.wait(targets.map((key) => _load(key, onError)));
  }

  Future<void> _load(
    MobileHostedReviewCommentCategory category,
    void Function(Object, StackTrace) onError,
  ) async {
    final page = _next[category];
    if (page == null || !_busy.add(category)) return;
    _errors.remove(category);
    try {
      final result = await client.hostedReviewCommentPage(
        snapshot,
        review,
        category,
        page,
      );
      if (result.category != category || result.page != page) {
        throw const FormatException('Unexpected discussion page.');
      }
      for (final item in result.items) {
        _rows[(item.kind, item.id)] = item;
      }
      if (result.hasMore) {
        _next[category] = page + 1;
      } else {
        _next.remove(category);
      }
      if (result.capped) _capped.add(category);
    } on Object catch (error, stack) {
      _errors.add(category);
      onError(error, stack);
    } finally {
      _busy.remove(category);
    }
  }
}

int compareHostedReviewComments(
  MobileHostedReviewComment a,
  MobileHostedReviewComment b,
) {
  final time = a.createdAt.compareTo(b.createdAt);
  if (time != 0) return time;
  final kind = a.kind.compareTo(b.kind);
  if (kind != 0) return kind;
  final length = a.id.length.compareTo(b.id.length);
  return length != 0 ? length : a.id.compareTo(b.id);
}

/// Inline filter groups root comments and their replies together, while
/// retaining replies whose root has not yet been loaded.
List<MobileHostedReviewComment> groupHostedReviewThreads(
  Iterable<MobileHostedReviewComment> comments,
) {
  final groups = <String, List<MobileHostedReviewComment>>{};
  for (final item in comments.where((item) => item.kind == 'inline')) {
    (groups[item.replyTo ?? item.id] ??= []).add(item);
  }
  for (final group in groups.values) {
    group.sort((a, b) {
      if (a.replyTo == null && b.replyTo != null) return -1;
      if (b.replyTo == null && a.replyTo != null) return 1;
      return compareHostedReviewComments(a, b);
    });
  }
  final ordered = groups.values.toList()
    ..sort((a, b) => compareHostedReviewComments(a.first, b.first));
  return [for (final group in ordered) ...group];
}
