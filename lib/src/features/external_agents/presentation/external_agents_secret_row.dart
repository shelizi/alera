import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/external_agents/application/external_agents_controller.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_row.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_words.dart';
import 'package:flutter/material.dart';

/// A secret can only be pasted or replaced. It is never shown again.
class const ExternalSecretRow({
  super.key,
  required final ExternalAgentsController controller,
  required final String secret,
  required final String title,
  required final String prefix,
  required final bool isSet,
  required final bool enabled,
}) extends StatefulWidget {
  @override
  State<ExternalSecretRow> createState() => _SecretRowState();
}

class _SecretRowState extends State<ExternalSecretRow> {
  final TextEditingController _value = TextEditingController();
  String? _problem;

  @override
  void dispose() {
    _value.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final value = _value.text.trim();
    // A secret does not stay on the screen, whether it was taken or not.
    _value.clear();
    if (!value.startsWith(widget.prefix)) {
      setState(() => _problem = 'This does not look like the right value.');
      return;
    }
    final refused = await widget.controller.setSecret(widget.secret, value);
    if (!mounted) return;
    setState(() => _problem = refused);
  }

  @override
  Widget build(BuildContext context) => ExternalRow(
    title: context.tr(widget.title),
    details: <Widget>[
      ExternalNote(
        context.tr(
          !widget.enabled
              ? 'Save the Slack settings first.'
              : widget.isSet
              ? 'Saved. It is not shown again.'
              : 'Not set.',
        ),
      ),
      if (_problem case final problem?)
        ExternalNote(
          externalReason(context, problem),
          color: AleraTokens.error,
        ),
    ],
    controls: <Widget>[
      SizedBox(
        width: 220,
        child: TextField(
          key: ValueKey('external-slack-${widget.secret}'),
          controller: _value,
          enabled: widget.enabled,
          obscureText: true,
          enableSuggestions: false,
          autocorrect: false,
        ),
      ),
      OutlinedButton(
        key: ValueKey('external-slack-save-${widget.secret}'),
        onPressed: widget.enabled ? _save : null,
        child: Text(context.tr(widget.isSet ? 'Replace' : 'Save')),
      ),
    ],
  );
}
