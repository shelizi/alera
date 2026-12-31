import 'dart:async';

import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/workbench/presentation/web_preview_launchers.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Lets the links to web pages of a chat open in a tab or in the default
/// browser.
class const ManagementDesktopWebLinks({super.key, required final Widget child})
    extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) => ManagementWebLinks(
    onOpen: (address, at) => unawaited(_open(context, ref, address, at)),
    child: child,
  );

  static Future<void> _open(
    BuildContext context,
    WidgetRef ref,
    String address,
    Offset at,
  ) async {
    if (!context.mounted) return;
    final chats = ref.read(managementBotTabsProvider.notifier);
    // A chat that fills the work area would hide the new tab.
    if (await showWebLinkMenu(context, position: at, link: address)) {
      chats.showWorkspace();
      if (!context.mounted) return;
      // So would a message shown above the chat.
      final chat = ModalRoute.of(context);
      if (chat != null) {
        Navigator.of(context).popUntil((route) => identical(route, chat));
      }
    }
  }
}
