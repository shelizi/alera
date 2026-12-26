import 'package:alera_web/src/app/theme/alera_web_theme.dart';
import 'package:alera_web/src/app/unload_guard.dart';
import 'package:alera_web/src/app/web_app_shell.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/account/infra/browser_device_identity_store.dart';
import 'package:alera_web/src/features/account/infra/tab_session_store.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/link_opener.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/infra/browser_layout_store.dart';
import 'package:alera_web/src/features/workbench/infra/browser_link_opener.dart';
import 'package:alera_web/src/features/workbench/infra/browser_terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/infra/tab_place_store.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  // The workbench has context menus of its own.
  await BrowserContextMenu.disableContextMenu();
  final container = ProviderContainer(
    overrides: [
      deviceIdentityStoreProvider.overrideWithValue(
        BrowserDeviceIdentityStore(),
      ),
      webSessionStoreProvider.overrideWithValue(TabSessionStore()),
      workbenchPlaceStoreProvider.overrideWithValue(TabPlaceStore()),
      workbenchLayoutStoreProvider.overrideWithValue(BrowserLayoutStore()),
      linkOpenerProvider.overrideWithValue(openInNewTab),
      terminalTransferProvider.overrideWithValue(BrowserTerminalTransfer()),
    ],
  );
  try {
    // Before the first frame, so a reload does not flash the sign-in page.
    await container.read(webAccountControllerProvider.notifier).restore();
  } on Object catch (error) {
    debugPrint('Could not resume the session: ${error.runtimeType}');
  }
  // Without a session this is a new visit or a duplicated tab, and opening the
  // same Host there would disconnect the original.
  if (container.read(webAccountControllerProvider) == null) {
    container.read(workbenchPlaceControllerProvider.notifier).close();
  }
  container.listen(
    documentDraftsProvider,
    (_, _) => guardUnload(
      unsaved: container.read(documentDraftsProvider.notifier).hasUnsaved,
    ),
  );
  runApp(
    UncontrolledProviderScope(
      container: container,
      child: MaterialApp(
        title: 'Alera Web',
        debugShowCheckedModeBanner: false,
        theme: buildAleraWebTheme(),
        home: const WebAppShell(),
      ),
    ),
  );
}
