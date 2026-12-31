import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/updater/infra/mobile_external_browser.dart';
import 'package:flutter/material.dart';

/// Opens the links to web pages of a chat in the browser of the phone.
class const MobileWebLinks({
  super.key,
  required final Widget child,

  /// Injected so tests do not reach the browser.
  final Future<bool> Function(Uri url) openUrl = openMobileExternalBrowser,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ManagementWebLinks(
    onOpen: (address, _) => unawaited(_open(context, address)),
    child: child,
  );

  Future<void> _open(BuildContext context, String address) async {
    var opened = false;
    try {
      opened = await openUrl(.parse(address));
    } catch (_) {
      // Said below, like an answer that nothing opened it.
    }
    if (opened || !context.mounted) return;
    ScaffoldMessenger.maybeOf(context)?.showSnackBar(
      const SnackBar(content: MobileText('Could not open the web page.')),
    );
  }
}
