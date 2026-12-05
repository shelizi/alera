import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

class MobileWorkspaceGoToLineDialog extends StatefulWidget {
  const MobileWorkspaceGoToLineDialog({
    super.key,
    required this.lineCount,
    required this.currentLine,
  });

  final int lineCount;
  final int currentLine;

  @override
  State<MobileWorkspaceGoToLineDialog> createState() =>
      _MobileWorkspaceGoToLineDialogState();
}

class _MobileWorkspaceGoToLineDialogState
    extends State<MobileWorkspaceGoToLineDialog> {
  late final TextEditingController _line;
  final _form = GlobalKey<FormState>();

  @override
  void initState() {
    super.initState();
    final initial = widget.currentLine.toString();
    _line = TextEditingController.fromValue(
      TextEditingValue(
        text: initial,
        selection: TextSelection(baseOffset: 0, extentOffset: initial.length),
      ),
    );
  }

  @override
  void dispose() {
    _line.dispose();
    super.dispose();
  }

  void _submit() {
    if (_form.currentState!.validate()) {
      Navigator.pop(context, int.parse(_line.text));
    }
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Go to line'),
      content: Form(
        key: _form,
        child: TextFormField(
          controller: _line,
          autofocus: true,
          keyboardType: TextInputType.number,
          textInputAction: TextInputAction.go,
          inputFormatters: [FilteringTextInputFormatter.digitsOnly],
          decoration: InputDecoration(
            labelText: 'Line number',
            helperText: '1–${widget.lineCount}',
          ),
          validator: (value) {
            final line = int.tryParse(value ?? '');
            return line == null || line < 1 || line > widget.lineCount
                ? 'Enter a line between 1 and ${widget.lineCount}'
                : null;
          },
          onFieldSubmitted: (_) => _submit(),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        FilledButton(onPressed: _submit, child: const Text('Go')),
      ],
    );
  }
}
