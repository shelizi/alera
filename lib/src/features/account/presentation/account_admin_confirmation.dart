import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/account/domain/admin_account.dart';
import 'package:flutter/material.dart';

/// Says what the change does and asks for the password again. Returns the typed
/// password (empty when none is needed), or null when cancelled.
Future<String?> confirmAccountChange(
  BuildContext context, {
  required AdminAccount account,
  required AdminAccountAction action,
  required bool passwordRequired,
}) => showDialog<String>(
  context: context,
  builder: (_) => _AccountChangeDialog(
    account: account,
    action: action,
    passwordRequired: passwordRequired,
  ),
);

class const _AccountChangeDialog({
  required final AdminAccount account,
  required final AdminAccountAction action,
  required final bool passwordRequired,
}) extends StatefulWidget {
  @override
  State<_AccountChangeDialog> createState() => _AccountChangeDialogState();
}

class _AccountChangeDialogState extends State<_AccountChangeDialog> {
  final _password = TextEditingController();

  @override
  void dispose() {
    _password.dispose();
    super.dispose();
  }

  void _confirm() {
    if (widget.passwordRequired && _password.text.isEmpty) return;
    Navigator.of(context).pop(_password.text);
  }

  @override
  Widget build(BuildContext context) {
    final account = widget.account;
    final removes = widget.action == AdminAccountAction.remove;
    final label = switch (widget.action) {
      .grantAdmin => 'Make Administrator',
      .revokeAdmin => 'Remove Administrator',
      .remove => 'Remove Account',
    };
    return AlertDialog(
      title: Text(context.tr(label)),
      content: SingleChildScrollView(
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .start,
          spacing: AleraTokens.space8,
          children: <Widget>[
            Text(account.email),
            if (removes) ...<Widget>[
              Text(
                context.tr(
                  'This cannot be undone. The account can no longer sign in, and these are lost with it:',
                ),
              ),
              Text(
                account.deviceNames.isEmpty
                    ? context.tr('No devices')
                    : account.deviceNames.join('\n'),
              ),
              Text(
                '${context.tr('Saved settings versions')}: ${account.settingsRevisions}\n'
                '${context.tr('Saved Bot settings versions')}: ${account.botsRevisions}',
              ),
            ],
            if (widget.passwordRequired)
              TextField(
                controller: _password,
                obscureText: true,
                autofocus: true,
                decoration: InputDecoration(
                  labelText: context.tr('Your Password'),
                ),
                onSubmitted: (_) => _confirm(),
              ),
          ],
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(context.tr('Cancel')),
        ),
        FilledButton(onPressed: _confirm, child: Text(context.tr(label))),
      ],
    );
  }
}
