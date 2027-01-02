import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera_mobile/src/features/accounts/domain/cloud_admin_account.dart';
import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:flutter/material.dart';

/// Translates a sentence of this screen. The phone app and the browser client
/// share the screen and keep their own translations.
typedef AccountAdminText = String Function(
  String source, [
  Map<String, String> values,
]);

/// Account management of a private server, for its administrators.
class const AccountAdminScreen({
  super.key,
  required final Future<CloudAdminAccounts?> Function() load,
  required final Future<void> Function(
    String accountId,
    CloudAdminAction action,
    String? password,
  )
  change,
  required final AccountAdminText text,
}) extends StatefulWidget {
  @override
  State<AccountAdminScreen> createState() => _AccountAdminScreenState();
}

class _AccountAdminScreenState extends State<AccountAdminScreen> {
  static const _listWidth = 640.0;

  late Future<CloudAdminAccounts?> _accounts = widget.load();
  bool _busy = false;

  void _reload() => setState(() {
    _accounts = widget.load();
  });

  Future<void> _run(
    CloudAdminAccount account,
    CloudAdminAction action,
    bool passwordRequired,
  ) async {
    final answer = await showDialog<String>(
      context: context,
      builder: (_) => _ConfirmAccountChange(
        account: account,
        action: action,
        passwordRequired: passwordRequired,
        text: widget.text,
      ),
    );
    if (answer == null || !mounted) return;
    setState(() => _busy = true);
    try {
      await widget.change(account.id, action, passwordRequired ? answer : null);
    } on Object catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text(_errorText(error))),
        );
      }
    } finally {
      if (mounted) {
        setState(() => _busy = false);
        _reload();
      }
    }
  }

  String _errorText(Object error) => switch (error) {
    AleraCloudException(code: 'admin_password_invalid') => widget.text(
      'The password is wrong.',
    ),
    AleraCloudException(code: 'recent_sign_in_required') => widget.text(
      'Sign out, sign in again and repeat this within ten minutes.',
    ),
    AleraCloudException(code: 'last_administrator') => widget.text(
      'This is the last administrator. Make another account an administrator first.',
    ),
    AleraCloudException(code: 'admin_required') => widget.text(
      'Only an administrator of this server can manage accounts.',
    ),
    _ => error.toString(),
  };

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(
        title: Text(widget.text('Account Management')),
        actions: <Widget>[
          IconButton(
            tooltip: widget.text('Refresh'),
            onPressed: _reload,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: FutureBuilder<CloudAdminAccounts?>(
          future: _accounts,
          builder: (context, snapshot) {
            if (snapshot.connectionState != ConnectionState.done) {
              return const Center(child: CircularProgressIndicator());
            }
            final list = snapshot.data;
            if (list == null) {
              return AleraEmptyState(
                title: widget.text('Account Management'),
                message: snapshot.hasError
                    ? _errorText(snapshot.error!)
                    : widget.text(
                        'Only an administrator of this server can manage accounts.',
                      ),
                icon: Icons.warning_amber_outlined,
              );
            }
            return Align(
              alignment: .topCenter,
              child: SizedBox(
                width: _listWidth,
                child: ListView(
                  padding: AleraTokens.pagePadding,
                  children: <Widget>[
                    for (final account in list.accounts)
                      _card(account, list.passwordRequired),
                  ],
                ),
              ),
            );
          },
        ),
      ),
    );
  }

  Widget _card(CloudAdminAccount account, bool passwordRequired) {
    final marks = [
      if (account.admin) widget.text('Administrator'),
      if (account.current) widget.text('This Account'),
    ];
    final lines = [
      if (marks.isNotEmpty) marks.join(' · '),
      widget.text('Created: {time}', {'time': _time(account.createdAt)}),
      widget.text('Last sign-in: {time}', {
        'time': _time(account.lastSignInAt),
      }),
      widget.text('Devices: {count}', {
        'count': '${account.deviceNames.length}',
      }),
    ];
    final actions = <(CloudAdminAction, String)>[
      if (!account.admin) (.grantAdmin, 'Make Administrator'),
      if (account.admin) (.revokeAdmin, 'Remove Administrator'),
      if (!account.current) (.remove, 'Remove Account'),
    ];
    return Card(
      child: ListTile(
        title: Text(account.email),
        subtitle: Text(lines.join('\n')),
        isThreeLine: true,
        trailing: PopupMenuButton<CloudAdminAction>(
          tooltip: widget.text('Account Actions'),
          enabled: !_busy,
          onSelected: (action) =>
              unawaited(_run(account, action, passwordRequired)),
          itemBuilder: (_) => [
            for (final (action, label) in actions)
              PopupMenuItem(value: action, child: Text(widget.text(label))),
          ],
        ),
      ),
    );
  }

  String _time(DateTime? value) {
    if (value == null) return widget.text('Unknown');
    final local = value.toLocal();
    String two(int number) => number.toString().padLeft(2, '0');
    return '${local.year}-${two(local.month)}-${two(local.day)} '
        '${two(local.hour)}:${two(local.minute)}';
  }
}

/// Says what the change does and asks for the password again. Pops the typed
/// password (empty when none is needed), or null when cancelled.
class const _ConfirmAccountChange({
  required final CloudAdminAccount account,
  required final CloudAdminAction action,
  required final bool passwordRequired,
  required final AccountAdminText text,
}) extends StatefulWidget {
  @override
  State<_ConfirmAccountChange> createState() => _ConfirmAccountChangeState();
}

class _ConfirmAccountChangeState extends State<_ConfirmAccountChange> {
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
    final text = widget.text;
    final account = widget.account;
    final values = {'email': account.email};
    final (title, label) = switch (widget.action) {
      .grantAdmin => (
        text('Make {email} an administrator?', values),
        text('Make Administrator'),
      ),
      .revokeAdmin => (
        text('Remove administrator rights of {email}?', values),
        text('Remove Administrator'),
      ),
      .remove => (text('Remove {email}?', values), text('Remove Account')),
    };
    final removes = widget.action == CloudAdminAction.remove;
    return AlertDialog(
      title: Text(title),
      content: SingleChildScrollView(
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .start,
          spacing: AleraTokens.space8,
          children: <Widget>[
            if (removes) ...<Widget>[
              Text(
                text(
                  'This cannot be undone. The account can no longer sign in, and these are lost with it:',
                ),
              ),
              Text(
                account.deviceNames.isEmpty
                    ? text('No devices')
                    : account.deviceNames.join('\n'),
              ),
              Text(
                text('Saved settings: {settings}, saved Bot settings: {bots}', {
                  'settings': '${account.settingsRevisions}',
                  'bots': '${account.botsRevisions}',
                }),
              ),
            ],
            if (widget.passwordRequired)
              TextField(
                controller: _password,
                obscureText: true,
                autofocus: true,
                decoration: InputDecoration(labelText: text('Your Password')),
                onSubmitted: (_) => _confirm(),
              ),
          ],
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(text('Cancel')),
        ),
        FilledButton(
          style: removes
              ? FilledButton.styleFrom(
                  backgroundColor: AleraTokens.error,
                  foregroundColor: AleraTokens.onError,
                )
              : null,
          onPressed: _confirm,
          child: Text(label),
        ),
      ],
    );
  }
}
