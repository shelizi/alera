import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_host_reason.dart';
import 'management_localizations.dart';
import 'management_place_line.dart';
import 'management_review_buttons.dart';
import 'management_room_changes_card.dart';
import 'management_transcript_line.dart' show ManagementSpinner;

/// Which changes of a worktree are shown.
enum ManagementReviewScope { branch, work, uncommitted }

/// Draws a part of [ManagementReviewPage] with the Git views of the app.
/// [refreshed] is another one after each refresh.
typedef ManagementReviewBuilder = Widget Function(
  BuildContext context,
  ManagementReview review,
  int refreshed,
);

/// A worktree looked at from a chat. It says where that is, reads only, and
/// leaves the worktree that is open as it is.
class ManagementReviewPage extends StatefulWidget {
  const ManagementReviewPage({
    super.key,
    required this.client,
    required this.target,
    required this.view,
    required this.branchChanges,
    required this.uncommitted,
    required this.graph,
    this.openWorktree,
    this.hostName,
    this.onRefresh,
    this.touch = false,
  });
  final ManagementAgentClient client;
  final ManagementReviewTarget target;
  final ManagementReviewView view;

  /// From where the branch began to its last commit.
  final ManagementReviewBuilder branchChanges;
  final ManagementReviewBuilder uncommitted;
  final ManagementReviewBuilder graph;

  /// Goes to the worktree itself. False when that was not possible.
  final Future<bool> Function(ManagementReview review)? openWorktree;

  /// The computer the worktree is on. Null while there is only one.
  final String? hostName;

  /// Forgets what the Git views of the app keep.
  final VoidCallback? onRefresh;
  final bool touch;

  @override
  State<ManagementReviewPage> createState() => _ManagementReviewPageState();
}

class _ManagementReviewPageState extends State<ManagementReviewPage> {
  final _diffs = ManagementRoomDiffs();
  ManagementReview? _review;
  Object? _error;
  bool _loading = false;
  bool _notOpened = false;
  int _refreshed = 0;
  ManagementReviewScope _scope = ManagementReviewScope.branch;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    if (_loading) return;
    setState(() => _loading = true);
    try {
      final review = await widget.client.roomReview(widget.target);
      if (!mounted) return;
      setState(() {
        _review = review;
        _error = null;
        _refreshed++;
        // What is loaded belongs to the state before.
        _diffs
          ..open.clear()
          ..loaded.clear();
        if (_scope == ManagementReviewScope.work && review.work == null) {
          _scope = ManagementReviewScope.branch;
        }
      });
    } catch (error) {
      if (mounted) setState(() => _error = error);
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  void _refresh() {
    widget.onRefresh?.call();
    unawaited(_load());
  }

  Future<void> _open(ManagementReview review) async {
    final opened = await widget.openWorktree!(review);
    if (mounted) setState(() => _notOpened = !opened);
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final review = _review;
    return Material(
      color: theme.colorScheme.surface,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _heading(context, review),
          if (widget.view == ManagementReviewView.changes &&
              review?.state == ManagementReviewState.ready)
            _scopes(context, review!),
          if (_notOpened)
            _note(context, 'This worktree could not be opened.', compact: true),
          if (_error != null && review != null)
            _note(context, _reason, compact: true),
          const Divider(height: 1),
          Expanded(child: _body(context, review)),
        ],
      ),
    );
  }

  String get _reason =>
      managementHostReason(_error!) ?? 'The worktree could not be read.';

  Widget _heading(BuildContext context, ManagementReview? review) {
    final known = review != null && review.workspaceName.isNotEmpty;
    final open = widget.openWorktree;
    final place = ManagementPlaceLine(
      key: const Key('management-review-place'),
      icon: widget.view == ManagementReviewView.graph
          ? Icons.account_tree_outlined
          : Icons.difference_outlined,
      style: Theme.of(context).textTheme.titleSmall,
      text: managementPlaceText(
        host: widget.hostName,
        project: review?.projectName,
        worktree: known ? review.workspaceName : widget.target.workspaceName,
        branch: review?.branch,
      ),
    );
    final refresh = IconButton(
      key: const Key('management-review-refresh'),
      tooltip: managementText(context, 'Refresh'),
      iconSize: 18,
      onPressed: _loading ? null : _refresh,
      icon: const Icon(Icons.refresh),
    );
    final button = open == null || review?.state != ManagementReviewState.ready
        ? null
        : TextButton.icon(
            key: const Key('management-review-open'),
            onPressed: () => unawaited(_open(review!)),
            icon: const Icon(Icons.open_in_new, size: 16),
            label: const ManagementText(
              'Open in This Worktree',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
          );
    return Padding(
      padding: const EdgeInsets.fromLTRB(12, 6, 6, 6),
      child: LayoutBuilder(
        builder: (context, box) {
          // The place needs the whole line where there is little room.
          final narrow = box.maxWidth < 520;
          final line = Row(
            children: [
              Expanded(child: place),
              refresh,
              if (!narrow) ?button,
            ],
          );
          return narrow && button != null
              ? Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [line, button],
                )
              : line;
        },
      ),
    );
  }

  Widget _scopes(BuildContext context, ManagementReview review) => Padding(
    padding: const EdgeInsets.fromLTRB(12, 0, 12, 8),
    child: SingleChildScrollView(
      scrollDirection: Axis.horizontal,
      child: SegmentedButton<ManagementReviewScope>(
        key: const Key('management-review-scope'),
        showSelectedIcon: false,
        style: SegmentedButton.styleFrom(
          visualDensity: widget.touch
              ? VisualDensity.standard
              : VisualDensity.compact,
          textStyle: Theme.of(context).textTheme.labelMedium,
        ),
        segments: [
          ButtonSegment(
            value: ManagementReviewScope.branch,
            label: ManagementText(
              review.baseName == null ? 'This Branch' : 'vs {base}',
              values: {'base': review.baseName},
            ),
          ),
          if (review.work != null)
            const ButtonSegment(
              value: ManagementReviewScope.work,
              label: ManagementText('This Work'),
            ),
          const ButtonSegment(
            value: ManagementReviewScope.uncommitted,
            label: ManagementText('Uncommitted'),
          ),
        ],
        selected: {_scope},
        onSelectionChanged: (chosen) => setState(() => _scope = chosen.single),
      ),
    ),
  );

  Widget _note(
    BuildContext context,
    String text, {
    Map<String, Object?> values = const {},
    bool compact = false,
  }) {
    final words = ManagementText(
      text,
      values: values,
      textAlign: compact ? TextAlign.start : TextAlign.center,
      style: Theme.of(context).textTheme.bodyMedium
          ?.copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant),
    );
    return compact
        ? Padding(
            padding: const EdgeInsets.fromLTRB(12, 0, 12, 8),
            child: words,
          )
        : Center(
            child: Padding(padding: const EdgeInsets.all(24), child: words),
          );
  }

  Widget _body(BuildContext context, ManagementReview? review) {
    if (review == null) {
      return _error == null
          ? const Center(child: ManagementSpinner.indeterminate())
          : _note(context, _reason);
    }
    switch (review.state) {
      case ManagementReviewState.gone:
        return _note(
          context,
          'This worktree was removed, so there is nothing to show.',
        );
      case ManagementReviewState.noGit:
        return _note(
          context,
          'This folder is not in Git, so there are no changes to compare.',
        );
      case ManagementReviewState.failed:
        return _note(context, 'The worktree could not be read.');
      case ManagementReviewState.ready:
        break;
    }
    if (review.head == null) {
      return _note(context, 'This repository has no commits yet.');
    }
    if (widget.view == ManagementReviewView.graph) {
      return widget.graph(context, review, _refreshed);
    }
    return switch (_scope) {
      ManagementReviewScope.branch when review.onBase => _note(
        context,
        'This worktree is on the base branch {branch} itself. Look at Uncommitted instead.',
        values: {'branch': review.branch},
      ),
      ManagementReviewScope.branch when review.mergeBase == null => _note(
        context,
        'No base branch to compare with was found.',
      ),
      ManagementReviewScope.branch when review.mergeBase == review.head =>
        _note(
          context,
          'This branch has no commits that {base} does not have.',
          values: {'base': review.baseName},
        ),
      ManagementReviewScope.branch => widget.branchChanges(
        context,
        review,
        _refreshed,
      ),
      ManagementReviewScope.uncommitted => widget.uncommitted(
        context,
        review,
        _refreshed,
      ),
      ManagementReviewScope.work => SingleChildScrollView(
        key: const Key('management-review-work'),
        padding: const EdgeInsets.all(12),
        child: ManagementRoomChangesCard(
          messageId: review.workMessageId ?? 'open',
          changes: review.work!,
          diffs: _diffs,
          touch: widget.touch,
          load: (file) => _change(review, file),
        ),
      ),
    };
  }

  Future<ManagementToolDetail> _change(
    ManagementReview review,
    ManagementFileChange file,
  ) async {
    for (final known in review.workFiles) {
      if (known.change.path == file.path) {
        return managementChangeDetail(file, known.patch ?? '', known.truncated);
      }
    }
    final message = review.workMessageId;
    if (message == null) return const ManagementToolDetail();
    final diff = await widget.client.roomChangeDiff(message, file.path);
    return managementChangeDetail(file, diff.patch, diff.truncated);
  }
}
