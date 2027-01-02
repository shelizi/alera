import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Opens account management. Nothing is shown unless the server says that this
/// account is an administrator.
class const AccountAdminButton({super.key}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<AccountAdminButton> createState() => _AccountAdminButtonState();
}

class _AccountAdminButtonState extends ConsumerState<AccountAdminButton> {
  bool _manages = false;

  @override
  void initState() {
    super.initState();
    unawaited(_ask());
  }

  Future<void> _ask() async {
    try {
      final accounts = await ref
          .read(webAccountControllerProvider)
          ?.listAdminAccounts();
      if (mounted) setState(() => _manages = accounts != null);
    } on Object {
      // Without an answer there is no button. The next visit asks again.
    }
  }

  Future<void> _open() async {
    final session = ref.read(webAccountControllerProvider);
    if (session == null) return;
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (context) => AccountAdminScreen(
          load: session.listAdminAccounts,
          change: session.changeAdminAccount,
          text: (source, [values = const {}]) => context.tr(source, values),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) => _manages
      ? IconButton(
          tooltip: context.tr('Account Management'),
          onPressed: () => unawaited(_open()),
          icon: const Icon(LucideIcons.users),
        )
      : const SizedBox.shrink();
}
