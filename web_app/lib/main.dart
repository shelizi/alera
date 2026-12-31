import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/fonts/web_fonts.dart';
import 'package:alera_web/src/app/localization/browser_language_store.dart';
import 'package:alera_web/src/app/localization/web_language.dart';
import 'package:alera_web/src/app/browser_page_state.dart';
import 'package:alera_web/src/app/page_state.dart';
import 'package:alera_web/src/features/management/application/file_saver.dart';
import 'package:alera_web/src/features/management/application/open_chats.dart';
import 'package:alera_web/src/features/management/infra/browser_file_saver.dart';
import 'package:alera_web/src/app/theme/alera_web_theme.dart';
import 'package:alera_web/src/app/unload_guard.dart';
import 'package:alera_web/src/app/web_app_shell.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/account/infra/browser_device_identity_store.dart';
import 'package:alera_web/src/features/account/infra/browser_session_store.dart';
import 'package:alera_web/src/features/version/application/web_update_ports.dart';
import 'package:alera_web/src/features/version/infra/browser_update.dart';
import 'package:alera_web/src/features/version/presentation/page_activity.dart';
import 'package:alera_web/src/features/version/presentation/web_update_banner.dart';
import 'package:alera_web/src/features/workbench/application/agent_alerts.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/link_opener.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/infra/browser_agent_alerts.dart';
import 'package:alera_web/src/features/workbench/infra/browser_layout_store.dart';
import 'package:alera_web/src/features/workbench/infra/browser_link_opener.dart';
import 'package:alera_web/src/features/workbench/infra/browser_terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/infra/tab_place_store.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  // The workbench has context menus of its own.
  await BrowserContextMenu.disableContextMenu();
  final fonts = WebFonts().start();
  final sessions = browserSessionStore();
  final pageState = BrowserPageState();
  final container = ProviderContainer(
    overrides: [
      deviceIdentityStoreProvider.overrideWithValue(
        BrowserDeviceIdentityStore(),
      ),
      pageStateStoreProvider.overrideWithValue(pageState),
      webSessionStoreProvider.overrideWithValue(sessions),
      workbenchPlaceStoreProvider.overrideWithValue(
        TabPlaceStore(() => sessions.remembered),
      ),
      webLanguageStoreProvider.overrideWithValue(BrowserLanguageStore()),
      workbenchLayoutStoreProvider.overrideWithValue(BrowserLayoutStore()),
      agentAlertPortProvider.overrideWithValue(BrowserAgentAlerts()),
      linkOpenerProvider.overrideWithValue(openInNewTab),
      fileSaverProvider.overrideWithValue(downloadInBrowser),
      terminalTransferProvider.overrideWithValue(BrowserTerminalTransfer()),
      updateAttemptsProvider.overrideWithValue(BrowserUpdateAttempts()),
      pageReloadProvider.overrideWithValue(reloadPage),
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
    pageState.clear();
  }
  container.listen(webAccountControllerProvider, (_, session) {
    if (session == null) pageState.clear();
  });
  onPageHidden(() {
    if (container.read(webAccountControllerProvider) == null) return;
    container.read(documentDraftsProvider.notifier).keepForReload();
    final host = container.read(workbenchPlaceControllerProvider)?.runtimeId;
    if (host != null) keepMessagesForReload(container, host);
  });
  container.listen(
    documentDraftsProvider,
    (_, _) => guardUnload(
      unsaved: container.read(documentDraftsProvider.notifier).hasUnsaved,
    ),
    fireImmediately: true,
  );
  await fonts;
  runApp(
    UncontrolledProviderScope(container: container, child: const _AleraWeb()),
  );
}

final _dialogs = OpenDialogs();

class const _AleraWeb() extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final language = ref.watch(webLanguageProvider);
    return MaterialApp(
      title: 'Alera Web',
      debugShowCheckedModeBanner: false,
      theme: buildAleraWebTheme(),
      locale: language.explicitLocale,
      supportedLocales: mobileSupportedLocales,
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      localeListResolutionCallback: (preferred, _) =>
          resolveWebLocale(language, preferred),
      navigatorObservers: [_dialogs],
      builder: (_, child) => WebUpdateBanner(dialogs: _dialogs, child: child!),
      home: const WebAppShell(),
    );
  }
}
