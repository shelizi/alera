import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/material.dart';

/// Editing here changes a draft only. The caller must review and confirm
/// the exact resulting text before writing anything to Git or disk.
Future<String?> showNestedGitConflictEditor(
  BuildContext context, {
  required String path,
  required String initial,
  String? base,
  String? ours,
  String? theirs,
}) => showDialog<String>(
  context: context,
  builder: (_) => _NestedGitConflictEditor(
    path: path,
    initial: initial,
    base: base,
    ours: ours,
    theirs: theirs,
  ),
);

class _NestedGitConflictEditor extends StatefulWidget {
  const _NestedGitConflictEditor({
    required this.path,
    required this.initial,
    this.base,
    this.ours,
    this.theirs,
  });
  final String path, initial;
  final String? base, ours, theirs;
  @override
  State<_NestedGitConflictEditor> createState() =>
      _NestedGitConflictEditorState();
}

class _NestedGitConflictEditorState extends State<_NestedGitConflictEditor> {
  late final TextEditingController _controller;
  @override
  void initState() {
    super.initState();
    _controller = TextEditingController(text: widget.initial);
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  void _use(String text) {
    setState(() {
      _controller.text = text;
      _controller.selection = TextSelection.collapsed(offset: text.length);
    });
  }

  @override
  Widget build(BuildContext context) {
    final text = _controller.text;
    final valid = validNestedConflictText(text);
    return AlertDialog(
      title: const Text('Edit conflict result'),
      scrollable: true,
      content: SizedBox(
        width: 480,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(widget.path, maxLines: 2, overflow: TextOverflow.ellipsis),
            const Text(
              'Edit the full UTF-8 result. Remove conflict markers if needed. Nothing is written until you review and confirm.',
            ),
            Wrap(
              spacing: 4,
              children: [
                for (final item in [
                  ('Base', widget.base),
                  ('Ours', widget.ours),
                  ('Theirs', widget.theirs),
                ])
                  if (item.$2 != null)
                    TextButton(
                      key: ValueKey(
                        'nested-conflict-use-${item.$1.toLowerCase()}',
                      ),
                      onPressed: () => _use(item.$2!),
                      child: Text('Use ${item.$1}'),
                    ),
              ],
            ),
            TextField(
              key: const ValueKey('nested-conflict-editor-text'),
              controller: _controller,
              style: const TextStyle(fontFamily: 'monospace', fontSize: 13),
              minLines: 5,
              maxLines: 9,
              autocorrect: false,
              enableSuggestions: false,
              keyboardType: TextInputType.multiline,
              decoration: InputDecoration(
                border: const OutlineInputBorder(),
                labelText: 'Resolved text',
                helperText:
                    '${utf8.encode(text).length} / $maxNestedConflictTextBytes bytes',
                errorText: valid
                    ? null
                    : 'UTF-8 text must be at most 16 KiB with no NUL.',
              ),
              onChanged: (_) => setState(() {}),
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('nested-conflict-editor-save'),
          onPressed: valid
              ? () => Navigator.pop(context, _controller.text)
              : null,
          child: const Text('Use result'),
        ),
      ],
    );
  }
}
