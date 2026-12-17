import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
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
  bool _submitted = false;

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

  bool get _valid {
    final line = int.tryParse(_line.text);
    return line != null && line >= 1 && line <= widget.lineCount;
  }

  void _submit() {
    setState(() => _submitted = true);
    if (_valid) {
      Navigator.pop(context, int.parse(_line.text));
    }
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const MobileText('Go to line'),
      content: TextFormField(
        onChanged: (_) {
          if (_submitted) setState(() {});
        },
        controller: _line,
        autofocus: true,
        keyboardType: TextInputType.number,
        textInputAction: TextInputAction.go,
        inputFormatters: [FilteringTextInputFormatter.digitsOnly],

        forceErrorText: _submitted && !_valid
            ? mobileText(context, 'Enter a line between 1 and {count}', {
                'count': widget.lineCount,
              })
            : null,
        decoration: InputDecoration(
          labelText: mobileText(context, 'Line number'),
          helperText: '1–${widget.lineCount}',
        ),
        onFieldSubmitted: (_) => _submit(),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const MobileText('Cancel'),
        ),
        FilledButton(onPressed: _submit, child: const MobileText('Go')),
      ],
    );
  }
}
