import 'dart:async';
import 'dart:convert';

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/date_text.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:uuid/uuid.dart';

/// The comments of a pull request, and a field to add one.
class const ReviewDiscussion({
  super.key,
  required final MobileRuntimeClient client,
  required final MobileHostedReviewList reviews,
  required final MobileHostedReview review,
  required final MobileHostedReviewContent content,
  required final ValueChanged<WorkbenchDocument> onOpen,

  /// A comment was added on GitHub.
  required final VoidCallback onChanged,
}) extends StatefulWidget {
  @override
  State<ReviewDiscussion> createState() => _ReviewDiscussionState();
}

class _ReviewDiscussionState extends State<ReviewDiscussion> {
  static const _longest = 8192;

  final _text = TextEditingController();
  final _focus = FocusNode();
  late var _pager = _newPager();
  MobileHostedReviewComment? _replyTo;

  /// Kept until GitHub confirmed the comment, so that sending the same text
  /// again after a lost answer cannot add it twice.
  ({String id, String body, String? replyTo})? _attempt;
  bool _busy = false;

  MobileHostedReviewCommentPager _newPager() => .new(
    client: widget.client,
    snapshot: widget.reviews,
    review: widget.review,
    initial: widget.content,
  );

  @override
  void didUpdateWidget(ReviewDiscussion old) {
    super.didUpdateWidget(old);
    if (!identical(old.content, widget.content)) _pager = _newPager();
  }

  @override
  void dispose() {
    _text.dispose();
    _focus.dispose();
    super.dispose();
  }

  Future<void> _more() async {
    setState(() => _busy = true);
    await _pager.loadMore(
      null,
      onError: (error, _) {
        if (mounted) showError(context, error);
      },
    );
    if (mounted) setState(() => _busy = false);
  }

  Future<void> _send() async {
    final body = _text.text.trim();
    if (_busy || body.isEmpty) return;
    if (utf8.encode(body).length > _longest) {
      showError(context, StateError('This comment is too long.'));
      return;
    }
    final replyTo = _replyTo?.id;
    var attempt = _attempt;
    if (attempt?.body != body || attempt?.replyTo != replyTo) attempt = null;
    attempt ??= (
      id: const Uuid().v4().replaceAll('-', ''),
      body: body,
      replyTo: replyTo,
    );
    _attempt = attempt;
    setState(() => _busy = true);
    try {
      await widget.client.submitHostedReviewComment(
        .new(
          snapshot: widget.reviews,
          review: widget.review,
          attemptId: attempt.id,
          body: body,
          replyTo: replyTo,
        ),
      );
      _attempt = null;
      if (!mounted) return;
      _text.clear();
      _replyTo = null;
      widget.onChanged();
    } on Object catch (error) {
      if (mounted) showError(context, error);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final comments = _pager.comments;
    final open =
        widget.review.state == 'open' || widget.review.state == 'draft';
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Tr('Comments', style: text.labelLarge),
        const SizedBox(height: AleraTokens.space8),
        if (comments.isEmpty) Tr('No comments yet.', style: text.bodySmall),
        for (final comment in comments) _comment(comment),
        if (_pager.hasMore(null) &&
            widget.client.supportsWorkspaceGitHostedReviewPaging)
          TextButton(
            onPressed: _busy ? null : () => unawaited(_more()),
            child: const Tr('Load More'),
          ),
        if (open && widget.client.supportsWorkspaceGitHostedReviewComment) ...[
          const SizedBox(height: AleraTokens.space8),
          if (_replyTo case final to?)
            Row(
              children: [
                Expanded(
                  child: Text(
                    context.tr('Reply to {author}', {'author': to.author}),
                    overflow: .ellipsis,
                    style: text.labelSmall,
                  ),
                ),
                IconAction(
                  tooltip: 'Cancel Reply',
                  icon: LucideIcons.x,
                  size: AleraTokens.space24,
                  iconSize: AleraTokens.iconSm,
                  onPressed: () => setState(() => _replyTo = null),
                ),
              ],
            ),
          TextField(
            controller: _text,
            focusNode: _focus,
            minLines: 2,
            maxLines: 8,
            decoration: InputDecoration(
              hintText: context.tr('Write a comment'),
            ),
            onChanged: (_) => setState(() {}),
          ),
          const SizedBox(height: AleraTokens.space8),
          Align(
            alignment: .centerRight,
            child: FilledButton(
              onPressed: _busy || _text.text.trim().isEmpty
                  ? null
                  : () => unawaited(_send()),
              child: const Tr('Comment on GitHub'),
            ),
          ),
        ],
      ],
    );
  }

  Widget _comment(MobileHostedReviewComment comment) {
    final text = Theme.of(context).textTheme;
    final muted = text.labelSmall?.copyWith(color: AleraTokens.foregroundMuted);
    final at = DateTime.tryParse(comment.createdAt)?.toLocal();
    final place = comment.currentFileLocation;
    return Container(
      key: ValueKey((comment.kind, comment.id)),
      margin: EdgeInsets.only(
        bottom: AleraTokens.space8,
        left: comment.replyTo == null ? 0 : AleraTokens.space16,
      ),
      padding: const EdgeInsets.all(AleraTokens.space8),
      decoration: BoxDecoration(
        border: .all(color: AleraTokens.borderSubtle),
        borderRadius: .circular(AleraTokens.radiusMd),
      ),
      child: Column(
        crossAxisAlignment: .stretch,
        spacing: AleraTokens.space4,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  [
                    comment.author,
                    if (at != null) dateTimeText(context, at),
                  ].join('  '),
                  overflow: .ellipsis,
                  style: muted,
                ),
              ),
              if (comment.kind == 'inline' &&
                  comment.replyTo == null &&
                  widget.client.supportsWorkspaceGitHostedReviewComment)
                IconAction(
                  tooltip: 'Reply',
                  icon: LucideIcons.reply,
                  size: AleraTokens.space24,
                  iconSize: AleraTokens.iconSm,
                  onPressed: () {
                    setState(() => _replyTo = comment);
                    _focus.requestFocus();
                  },
                ),
            ],
          ),
          if (place != null)
            InkWell(
              onTap: () => widget.onOpen(
                .new(path: place.relativePath, line: place.line),
              ),
              child: Text(
                [place.relativePath, ?place.line].join(':'),
                overflow: .ellipsis,
                style: AleraTokens.monoStyle.copyWith(
                  color: AleraTokens.accent,
                ),
              ),
            ),
          if (_verdict(comment.state) case final verdict?)
            Tr(verdict, style: text.labelMedium),
          if (comment.body.isNotEmpty) ManagementMarkdown(source: comment.body),
          if (comment.bodyTruncated)
            Tr('The rest is on GitHub.', style: text.labelSmall),
        ],
      ),
    );
  }

  static String? _verdict(String? state) => switch (state?.toUpperCase()) {
    'APPROVED' => 'Approved',
    'CHANGES_REQUESTED' => 'Changes Requested',
    'DISMISSED' => 'Dismissed',
    _ => null,
  };
}
