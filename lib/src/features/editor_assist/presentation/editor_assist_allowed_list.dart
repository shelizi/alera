import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';

/// What the Host allowed by itself, so that acting without asking is never
/// acting unseen.
class EditorAssistAllowedList extends StatefulWidget {
  const EditorAssistAllowedList(this.items, {super.key});

  final List<ManagementJson> items;

  @override
  State<EditorAssistAllowedList> createState() =>
      _EditorAssistAllowedListState();
}

class _EditorAssistAllowedListState extends State<EditorAssistAllowedList> {
  bool _open = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Align(
          alignment: AlignmentDirectional.centerStart,
          child: TextButton.icon(
            onPressed: () => setState(() => _open = !_open),
            icon: Icon(_open ? Icons.expand_less : Icons.expand_more, size: 14),
            label: Text(
              managementText(context, 'Done Without Asking ({count})', {
                'count': '${widget.items.length}',
              }),
              style: theme.textTheme.labelSmall,
            ),
          ),
        ),
        if (_open)
          for (final one in widget.items)
            SelectableText(
              '${one['command'] ?? one['path'] ?? one['title'] ?? ''}',
              style: theme.textTheme.bodySmall?.copyWith(
                fontFamily: 'JetBrains Mono',
              ),
            ),
      ],
    );
  }
}
