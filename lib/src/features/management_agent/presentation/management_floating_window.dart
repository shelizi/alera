import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/providers.dart';
import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/design_system/feedback/alera_toast_host.dart';
import 'package:alera/src/features/keyboard/presentation/keyboard_shortcuts_scope.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs_store.dart';
import 'package:alera/src/features/management_agent/presentation/management_composer_drop_target.dart';
import 'package:alera/src/features/management_agent/presentation/management_desktop_panel.dart';
import 'package:alera/src/features/management_agent/presentation/management_floating_providers.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/text_actions/presentation/text_actions_scope.dart';
import 'package:alera/src/features/workbench/application/global_agent_dashboard_navigation.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The management agent in its own window. It shares the providers of the main
/// window, and so the Host connection, the conversation and the draft.
class ManagementFloatingWindow extends ConsumerWidget {
  const ManagementFloatingWindow({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final language = ref.watch(
      settingsControllerProvider.select(
        (settings) => settings.general.language,
      ),
    );
    return MaterialApp(
      title: 'Alera',
      debugShowCheckedModeBanner: false,
      theme: aleraDarkTheme,
      darkTheme: aleraDarkTheme,
      themeMode: ThemeMode.dark,
      locale: language == AppLanguage.system
          ? null
          : resolveAleraLocale(language, null),
      localeResolutionCallback: (locale, supportedLocales) =>
          resolveAleraLocale(AppLanguage.system, locale),
      supportedLocales: supportedAleraLocales,
      localizationsDelegates: const [
        AleraLocalizationsDelegate(),
        ...GlobalMaterialLocalizations.delegates,
      ],
      builder: (context, child) => Stack(
        children: [
          TextActionsScope(child: child ?? const SizedBox.shrink()),
          const AleraToastHost(),
        ],
      ),
      home: const Scaffold(
        body: KeyboardShortcutsScope(
          only: {.toggleManagementAgent},
          child: ManagementFloatingContent(),
        ),
      ),
    );
  }
}

class ManagementFloatingContent extends ConsumerWidget {
  const ManagementFloatingContent({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final floating = ref.watch(managementFloatingPanelProvider);
    void showChat(String id) {
      ref.read(globalAgentDashboardNavigationProvider.notifier).close();
      ref.read(managementBotTabsProvider.notifier).open(id);
    }

    return ListenableBuilder(
      listenable: floating,
      builder: (context, _) => floating.showsContent
          ? ManagementDesktopPanel(
              onClose: () => unawaited(floating.close()),
              onContinueInWorkArea: () =>
                  unawaited(floating.continueInMainWindow()),
              onOpenWorker: () => unawaited(floating.showMainWindow()),
              onShowChat: showChat,
              onShowRoom: () => showChat(ManagementBotTab.roomId),
              composerBuilder: (context, editor, composer) =>
                  managementWindowComposerDropTarget(
                    context,
                    editor,
                    composer,
                    ref.read(managementFloatingWindowProvider).drops,
                  ),
              takesKeyboard: true,
              navigationTarget: floating.target,
              window: ManagementPanelWindow(
                floating: true,
                onMove: () => unawaited(floating.moveToDock()),
                keepsOnTop: floating.keepsOnTop,
                onKeepOnTop: (value) => unawaited(floating.setKeepOnTop(value)),
              ),
            )
          : const SizedBox.shrink(),
    );
  }
}
