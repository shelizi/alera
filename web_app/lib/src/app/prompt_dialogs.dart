import 'package:alera_mobile/remote_client.dart' show AleraTokens;
import 'package:alera_web/src/app/localization/web_localizations.dart';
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
        title: Tr(title),
        content: SelectableText(context.tr(message)),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const Tr('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: Tr(action),
          ),
        ],
      ),
    ) ??
    false;

/// The new name, or null when cancelled or left unchanged. [invalid] explains
/// why a name cannot be used, or returns null when it can. [message] says what
/// the new name changes, where that is not plain.
Future<String?> askName(
  BuildContext context, {
  required String title,
  required String current,
  String action = 'Rename',
  String label = 'Name',
  int? maxLength,
  String? message,
  String? Function(String name)? invalid,
}) async {
  final name = await showDialog<String>(
    context: context,
    builder: (_) => _NameDialog(
      title: title,
      current: current,
      action: action,
      label: label,
      maxLength: maxLength,
      message: message,
      invalid: invalid,
    ),
  );
  return name == null || name.isEmpty || name == current ? null : name;
}

String errorText(Object error) => '$error'.replaceFirst(
  RegExp(r'^(Bad state|Unsupported operation|Exception): '),
  '',
);

void showError(BuildContext context, Object error) =>
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(
        content: switch (error) {
          LocalizedError(:final source, :final values) => Tr(
            source,
            values: values,
          ),
          _ => Tr(errorText(error)),
        },
      ),
    );

class const _NameDialog({
  required final String title,
  required final String current,
  required final String action,
  required final String label,
  required final int? maxLength,
  required final String? message,
  required final String? Function(String name)? invalid,
}) extends StatefulWidget {
  @override
  State<_NameDialog> createState() => _NameDialogState();
}

class _NameDialogState extends State<_NameDialog> {
  late final _name = TextEditingController(text: widget.current);

  String? get _problem {
    final name = _name.text.trim();
    return name.isEmpty ? null : widget.invalid?.call(name);
  }

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  void _submit() {
    if (_problem == null) Navigator.of(context).pop(_name.text.trim());
  }

  Widget _field(BuildContext context) => TextField(
    controller: _name,
    autofocus: true,
    maxLength: widget.maxLength,
    onChanged: (_) => setState(() {}),
    decoration: InputDecoration(
      labelText: context.tr(widget.label),
      errorText: switch (_problem) {
        final problem? => context.tr(problem),
        null => null,
      },
      errorMaxLines: 2,
    ),
    // Unlike onSubmitted, this keeps the focus when the name is refused.
    onEditingComplete: _submit,
  );

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Tr(widget.title),
    // The keyboard of a phone leaves little room for both.
    scrollable: widget.message != null,
    content: switch (widget.message) {
      final message? => Column(
        mainAxisSize: .min,
        crossAxisAlignment: .stretch,
        spacing: AleraTokens.space12,
        children: [Tr(message), _field(context)],
      ),
      null => _field(context),
    },
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Tr('Cancel'),
      ),
      FilledButton(
        onPressed: _problem == null ? _submit : null,
        child: Tr(widget.action),
      ),
    ],
  );
}
