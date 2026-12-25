import 'package:flutter/material.dart';

Future<bool> confirmAction(
  BuildContext context, {
  required String title,
  required String message,
  required String action,
}) async =>
    await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(title),
        content: SelectableText(message),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: Text(action),
          ),
        ],
      ),
    ) ??
    false;

/// The new name, or null when cancelled or left unchanged.
Future<String?> askName(
  BuildContext context, {
  required String title,
  required String current,
  String action = 'Rename',
  int? maxLength,
}) async {
  final name = await showDialog<String>(
    context: context,
    builder: (_) => _NameDialog(
      title: title,
      current: current,
      action: action,
      maxLength: maxLength,
    ),
  );
  return name == null || name.isEmpty || name == current ? null : name;
}

void showError(BuildContext context, Object error) {
  final text = '$error'.replaceFirst(
    RegExp(r'^(Bad state|Unsupported operation|Exception): '),
    '',
  );
  ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(text)));
}

class const _NameDialog({
  required final String title,
  required final String current,
  required final String action,
  required final int? maxLength,
}) extends StatefulWidget {
  @override
  State<_NameDialog> createState() => _NameDialogState();
}

class _NameDialogState extends State<_NameDialog> {
  late final _name = TextEditingController(text: widget.current);

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  void _submit() => Navigator.of(context).pop(_name.text.trim());

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(widget.title),
    content: TextField(
      controller: _name,
      autofocus: true,
      maxLength: widget.maxLength,
      decoration: const InputDecoration(labelText: 'Name'),
      onSubmitted: (_) => _submit(),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Text('Cancel'),
      ),
      FilledButton(onPressed: _submit, child: Text(widget.action)),
    ],
  );
}
