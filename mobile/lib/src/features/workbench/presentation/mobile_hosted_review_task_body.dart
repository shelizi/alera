import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/domain/review_comment_task_list.dart';
import 'package:flutter/material.dart';

/// Renders the same task markers as Classic. Other Markdown remains selectable
/// exactly as in the existing mobile comment body.
class MobileHostedReviewTaskBody extends StatelessWidget {
  const MobileHostedReviewTaskBody({
    super.key,
    required this.body,
    required this.truncated,
    this.onChanged,
  });
  final String body;
  final bool truncated;
  final void Function(int index, bool checked)? onChanged;

  @override
  Widget build(BuildContext context) {
    final items = truncated
        ? const <ReviewCommentTaskListItem>[]
        : findReviewCommentTaskListItems(body);
    if (items.isEmpty) {
      return SelectableText(
        body.isEmpty ? mobileText(context, 'No comment body.') : body,
      );
    }
    final children = <Widget>[];
    var cursor = 0;
    for (var index = 0; index < items.length; index++) {
      final item = items[index];
      final start = body.lastIndexOf('\n', item.markerOffset) + 1;
      final next = body.indexOf('\n', item.markerOffset);
      final end = next < 0 ? body.length : next;
      if (start > cursor) {
        children.add(SelectableText(body.substring(cursor, start)));
      }
      final prefix = body.substring(start, item.markerOffset - 1).trimRight();
      final label = body.substring(item.markerOffset + 2, end).trim();
      children.add(
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Checkbox(
              key: ValueKey(('review-task', index)),
              value: item.checked,
              onChanged: onChanged == null
                  ? null
                  : (value) {
                      if (value != null) onChanged!(index, value);
                    },
              visualDensity: VisualDensity.compact,
            ),
            Expanded(
              child: Padding(
                padding: const EdgeInsets.only(top: 10, bottom: 6),
                child: SelectableText(
                  prefix.isEmpty ? label : '$prefix $label',
                ),
              ),
            ),
          ],
        ),
      );
      cursor = next < 0 ? end : end + 1;
    }
    if (cursor < body.length) {
      children.add(SelectableText(body.substring(cursor)));
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: children,
    );
  }
}
