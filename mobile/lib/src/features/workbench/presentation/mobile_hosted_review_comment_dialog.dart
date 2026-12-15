import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:convert';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_hosted_review.dart';
import 'package:flutter/material.dart';

class MobileHostedReviewCommentDialog extends StatefulWidget {
  const MobileHostedReviewCommentDialog({
    super.key,
    required this.repository,
    required this.number,
    this.parent,
  });

  final String repository;
  final int number;
  final MobileHostedReviewComment? parent;

  @override
  State<MobileHostedReviewCommentDialog> createState() =>
      _MobileHostedReviewCommentDialogState();
}

class _MobileHostedReviewCommentDialogState
    extends State<MobileHostedReviewCommentDialog> {
  final _body = TextEditingController();

  @override
  void dispose() {
    _body.dispose();
    super.dispose();
  }

  @override
  Widget build(
    BuildContext context,
  ) => ValueListenableBuilder<TextEditingValue>(
    valueListenable: _body,
    builder: (context, value, _) {
      final bytes = utf8
          .encode(value.text.replaceAll('\r\n', '\n').replaceAll('\r', '\n'))
          .length;
      final valid =
          value.text.trim().isNotEmpty &&
          bytes <= 8192 &&
          !value.text.contains('\u0000');
      final parent = widget.parent;
      return AlertDialog(
        title: MobileText(
          parent == null ? 'New Review Comment' : 'Reply to Review Comment',
        ),
        content: SizedBox(
          width: 480,
          child: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  '${widget.repository} · #${widget.number}',
                  style: Theme.of(context).textTheme.titleSmall,
                ),
                if (parent != null) ...[
                  const SizedBox(height: AleraTokens.space8),
                  MobileText(
                    'Reply to #{id} · {author}',
                    values: {'id': parent.id, 'author': parent.author},
                  ),
                  if (parent.path != null) Text(parent.path!),
                  Text(
                    parent.body,
                    maxLines: 3,
                    overflow: TextOverflow.ellipsis,
                  ),
                ],
                const SizedBox(height: AleraTokens.space12),
                TextField(
                  key: const ValueKey('hosted-review-comment-body'),
                  controller: _body,
                  autofocus: true,
                  minLines: 3,
                  maxLines: 7,
                  maxLength: 8192,
                  decoration: InputDecoration(
                    labelText: mobileText(context, 'Comment'),
                    counterText: mobileText(context, '{bytes} / 8192 bytes', {
                      'bytes': bytes,
                    }),
                    errorText: bytes > 8192
                        ? mobileText(context, 'Comment is too large.')
                        : null,
                  ),
                ),
                const MobileText(
                  'This sends a real comment to the selected pull request.',
                ),
              ],
            ),
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed: valid ? () => Navigator.pop(context, value.text) : null,
            child: MobileText(parent == null ? 'Send Comment' : 'Send Reply'),
          ),
        ],
      );
    },
  );
}
