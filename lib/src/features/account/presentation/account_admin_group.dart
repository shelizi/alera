import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/forms/alera_setting_row.dart';
import 'package:alera/src/design_system/layout/alera_settings_group.dart';
import 'package:alera/src/features/account/application/alera_account_providers.dart';
import 'package:alera/src/features/account/domain/admin_account.dart';
import 'package:alera/src/features/account/presentation/account_admin_confirmation.dart';
import 'package:alera/src/features/account/presentation/account_device_review.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The accounts of the private server. Nothing is shown unless the server says
/// that the signed-in account is an administrator.
class const AccountAdminGroup({super.key}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<AccountAdminGroup> createState() => _AccountAdminGroupState();
}

class _AccountAdminGroupState extends ConsumerState<AccountAdminGroup> {
  AdminAccountReport? _report;
  bool _busy = false;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    try {
      final report = await ref
          .read(aleraAccountRepositoryProvider)
          .adminAccounts();
      if (mounted) setState(() => _report = report);
    } on Object {
      // An older Host or an unapproved desktop: there is nothing to manage.
      if (mounted) setState(() => _report = null);
    }
  }

  Future<void> _change(
    AdminAccount account,
    AdminAccountAction action,
    bool passwordRequired,
  ) async {
    final password = await confirmAccountChange(
      context,
      account: account,
      action: action,
      passwordRequired: passwordRequired,
    );
    if (password == null || !mounted) return;
    setState(() => _busy = true);
    try {
      await ref
          .read(aleraAccountRepositoryProvider)
          .changeAdminAccount(
            account.id,
            action,
            passwordRequired ? password : null,
          );
    } on Object catch (error) {
      if (mounted) {
        AleraToast.show(context, message: '$error', tone: .error);
      }
    }
    await _load();
    if (mounted) setState(() => _busy = false);
  }

  @override
  Widget build(BuildContext context) {
    final report = _report;
    if (report == null || !report.manages) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.only(top: AleraTokens.space16),
      child: AleraSettingsGroup(
        title: 'Account Management',
        description: 'Accounts of your private server. You cannot see what they hold.',
        children: <Widget>[
          for (final account in report.accounts)
            _row(context, account, report.passwordRequired),
        ],
      ),
    );
  }

  Widget _row(
    BuildContext context,
    AdminAccount account,
    bool passwordRequired,
  ) {
    String time(DateTime? value) => value == null
        ? context.tr('Unknown')
        : formatAccountDeviceTimestamp(value);
    void change(AdminAccountAction action) =>
        unawaited(_change(account, action, passwordRequired));
    return AleraSettingRow(
      title: account.email,
      description: [
        [
          if (account.admin) context.tr('Administrator'),
          if (account.current) context.tr('This Account'),
        ].join(' · '),
        '${context.tr('Created')}: ${time(account.createdAt)}',
        '${context.tr('Last sign-in')}: ${time(account.lastSignInAt)}',
        '${context.tr('Devices')}: ${account.deviceNames.length}',
      ].where((line) => line.isNotEmpty).join('\n'),
      child: Wrap(
        alignment: .end,
        spacing: AleraTokens.space8,
        runSpacing: AleraTokens.space6,
        children: <Widget>[
          OutlinedButton(
            onPressed: _busy
                ? null
                : () => change(account.admin ? .revokeAdmin : .grantAdmin),
            child: Text(
              context.tr(
                account.admin ? 'Remove Administrator' : 'Make Administrator',
              ),
            ),
          ),
          if (!account.current)
            TextButton(
              onPressed: _busy ? null : () => change(.remove),
              child: Text(context.tr('Remove Account')),
            ),
        ],
      ),
    );
  }
}
