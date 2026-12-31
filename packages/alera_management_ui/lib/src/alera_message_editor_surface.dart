import 'package:flutter/material.dart';

typedef AleraMessageEditorTextResolver = String Function(
  BuildContext context,
  String value,
);

/// Edits a queued message using copy and design tokens supplied by the app.
class AleraMessageEditorSurface extends StatefulWidget {
  const AleraMessageEditorSurface({
    super.key,
    required this.text,
    required this.onSave,
    required this.title,
    required this.messageLabel,
    required this.cancelLabel,
    required this.savingLabel,
    required this.saveMessageLabel,
    required this.saveAndRestartLabel,
    required this.textResolver,
    required this.saveErrorMessage,
    required this.errorColor,
    required this.restartNoticeSpacing,
    required this.errorSpacing,
    this.attachmentCount = 0,
    this.attachmentNotice,
    this.restartNotice,
    this.restartsHistory = false,
  });

  final String text;
  final Future<String?> Function(String text) onSave;
  final String title;
  final String messageLabel;
  final String cancelLabel;
  final String savingLabel;
  final String saveMessageLabel;
  final String saveAndRestartLabel;
  final AleraMessageEditorTextResolver textResolver;
  final String saveErrorMessage;
  final Color errorColor;
  final double restartNoticeSpacing;
  final double errorSpacing;
  final int attachmentCount;
  final String? attachmentNotice;
  final String? restartNotice;
  final bool restartsHistory;

  @override
  State<AleraMessageEditorSurface> createState() =>
      _AleraMessageEditorSurfaceState();
}

class _AleraMessageEditorSurfaceState
    extends State<AleraMessageEditorSurface> {
  late final _input = TextEditingController(text: widget.text);
  bool _saving = false;
  String? _error;

  @override
  void dispose() {
    _input.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    if (_saving ||
        (_input.text.trim().isEmpty && widget.attachmentCount == 0)) {
      return;
    }
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      final error = await widget.onSave(_input.text);
      if (!mounted) return;
      if (error == null) {
        Navigator.of(context).pop();
        return;
      }
      setState(() => _error = error);
    } catch (_) {
      if (mounted) setState(() => _error = widget.saveErrorMessage);
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: !_saving,
    child: AlertDialog(
      title: Text(widget.title),
      content: SingleChildScrollView(
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            TextField(
              controller: _input,
              autofocus: true,
              enabled: !_saving,
              minLines: 3,
              maxLines: 8,
              decoration: InputDecoration(labelText: widget.messageLabel),
            ),
            if (widget.attachmentCount > 0 && widget.attachmentNotice != null)
              Text(widget.attachmentNotice!),
            if (widget.restartsHistory && widget.restartNotice != null)
              Padding(
                padding: EdgeInsets.only(top: widget.restartNoticeSpacing),
                child: Text(widget.restartNotice!),
              ),
            if (_error != null)
              Padding(
                padding: EdgeInsets.only(top: widget.errorSpacing),
                child: Text(
                  widget.textResolver(context, _error!),
                  style: TextStyle(color: widget.errorColor),
                ),
              ),
          ],
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: _saving ? null : () => Navigator.of(context).pop(),
          child: Text(widget.cancelLabel),
        ),
        FilledButton(
          onPressed: _saving ? null : _save,
          child: Text(
            _saving
                ? widget.savingLabel
                : widget.restartsHistory
                ? widget.saveAndRestartLabel
                : widget.saveMessageLabel,
          ),
        ),
      ],
    ),
  );
}
