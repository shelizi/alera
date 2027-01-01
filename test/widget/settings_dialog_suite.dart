import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/providers.dart';
import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/agent_quota/domain/agent_quota.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_providers.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_registry.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_model_discovery_service.dart';
import 'package:alera/src/features/ai_assist/domain/ai_assist_settings.dart';
import 'package:alera/src/features/ai_assist/presentation/ai_assist_agent_choice.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/language_intelligence/application/language_intelligence_status_port.dart';
import 'package:alera/src/features/language_intelligence/application/language_intelligence_activity.dart';
import 'package:alera/src/app/language_intelligence_providers.dart';
import 'package:alera/src/features/language_intelligence/domain/language_id.dart';
import 'package:alera/src/features/language_intelligence/domain/language_intelligence_settings.dart';
import 'package:alera/src/features/language_intelligence/domain/language_intelligence_status.dart';
import 'package:alera/src/features/language_intelligence/domain/language_provider_descriptor.dart';
import 'package:alera/src/features/projects/application/project_repository.dart';
import 'package:alera/src/features/projects/application/project_config_service.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/remote_hosts/application/ssh_target_providers.dart';
import 'package:alera/src/features/remote_hosts/domain/ssh_target.dart';
import 'package:alera/src/features/remote_hosts/infra/runtime_ssh_target_repository.dart';
import 'package:alera/src/features/settings/application/settings_repository.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/settings/domain/editor_syntax_theme_catalog.dart';
import 'package:alera/src/features/settings/domain/terminal_theme_catalog.dart';
import 'package:alera/src/features/settings/infra/system_font_service.dart';
import 'package:alera/src/features/settings/presentation/panes/application_support_section.dart';
import 'package:alera/src/features/settings/presentation/panes/terminal_theme_picker.dart';
import 'package:alera/src/features/settings/presentation/rows/settings_rows.dart';
import 'package:alera/src/features/settings/presentation/settings_dialog.dart';
import 'package:alera/src/features/updater/application/update_service.dart';
import 'package:alera/src/features/updater/domain/alera_update.dart';
import 'package:alera/src/features/updater/domain/package_install_method.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera/src/shared/infra/runtime/runtime_change_coalescer.dart';
import 'package:alera/src/design_system/feedback/alera_color_swatch.dart';
import 'package:alera/src/design_system/forms/alera_checkbox.dart';
import 'package:alera/src/design_system/forms/alera_number_field.dart';
import 'package:alera/src/design_system/forms/alera_text_field.dart';
import 'package:alera/src/design_system/menus/alera_dropdown_entry.dart';
import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:flutter_colorpicker/flutter_colorpicker.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:plugin_platform_interface/plugin_platform_interface.dart';

import '../unit/fake_project_config.dart';

part 'settings_dialog_core_test_cases.dart';
part 'settings_dialog_agents_test_cases.dart';
part 'settings_dialog_editor_test_cases.dart';
part 'settings_dialog_project_test_cases.dart';
part 'settings_dialog_ai_assist_test_cases.dart';
part 'settings_dialog_quota_test_cases.dart';
part 'settings_dialog_terminal_test_cases.dart';
part 'settings_dialog_interaction_test_cases.dart';
part 'settings_dialog_test_harness.dart';

Future<ProviderContainer> _pumpSettingsDialog(
  WidgetTester tester, {
  _FakeGitHubStarController? starController,
  AleraSettings initialSettings = AleraSettings.defaults,
  SettingsRepository? settingsRepository,
  Size surfaceSize = const Size(1200, 900),
  SystemFontService? fontService,
  AiAssistModelDiscoveryService? modelDiscoveryService,
  String initialSectionId = 'application',
  String? initialProjectId,
  List<dynamic> extraOverrides = const <dynamic>[],
  Locale? locale,
  bool externalAgents = false,
}) async {
  await tester.binding.setSurfaceSize(surfaceSize);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  // Keep MediaQuery in sync with the surface so the adaptive dialog sizing
  // (width/height fractions) sees the intended screen size.
  tester.view.physicalSize = surfaceSize * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final repository =
      settingsRepository ?? _FakeSettingsRepository(initialSettings);
  final container = ProviderContainer(
    overrides: [
      settingsRepositoryProvider.overrideWithValue(repository),
      systemFontServiceProvider.overrideWithValue(
        fontService ??
            const _FakeSystemFontService(<String>[
              'Fira Code',
              'Menlo',
              'SF Mono',
            ]),
      ),
      aleraUpdateServiceProvider.overrideWithValue(_FakeUpdateService()),
      // The dialog asks what the Host can do; no test may reach a real one.
      runtimeHostCapabilityClientProvider.overrideWithValue(
        _FakeCapabilityClient(externalAgents),
      ),
      aiAssistModelDiscoveryServiceProvider.overrideWithValue(
        modelDiscoveryService ?? const _FakeAiAssistModelDiscoveryService(),
      ),
      if (starController != null)
        gitHubStarControllerProvider.overrideWith(() => starController),
      ...extraOverrides,
    ],
  );
  addTearDown(container.dispose);

  await tester.pumpWidget(
    UncontrolledProviderScope(
      container: container,
      child: MaterialApp(
        theme: buildAleraDarkTheme(),
        locale: locale,
        supportedLocales: supportedAleraLocales,
        localizationsDelegates: const <LocalizationsDelegate<dynamic>>[
          AleraLocalizationsDelegate(),
          ...GlobalMaterialLocalizations.delegates,
        ],
        home: SettingsDialog(
          initialSectionId: initialSectionId,
          initialProjectId: initialProjectId,
        ),
      ),
    ),
  );
  await tester.pump();
  await tester.pump();
  return container;
}

Future<void> _selectTerminalSection(WidgetTester tester) async {
  await tester.tap(find.text('Terminal').first);
  await tester.pump();
}

Future<void> _selectTerminalSectionByNav(WidgetTester tester) async {
  final nav = find.byKey(const ValueKey<String>('settings-nav-terminal'));
  await tester.ensureVisible(nav);
  await tester.pump();
  await tester.tap(nav);
  await tester.pump();
}

Future<void> _selectAiAssistSectionByNav(WidgetTester tester) async {
  final nav = find.byKey(const ValueKey<String>('settings-nav-aiAssist'));
  await tester.ensureVisible(nav);
  await tester.pump();
  await tester.tap(nav);
  await tester.pump();
}

// The cases run in several test files, so that they can run beside each other.
void registerSettingsDialogGeneralTests() {
  _registerSettingsDialogCoreTests();
  _registerSettingsDialogAgentsTests();
  _registerSettingsDialogEditorTests();
  _registerSettingsDialogProjectTests();
}

void registerSettingsDialogToolTests() {
  _registerSettingsDialogAiAssistTests();
  _registerSettingsDialogQuotaTests();
  _registerSettingsDialogTerminalTests();
}

void registerSettingsDialogInteractionTests() {
  _registerSettingsDialogAdvancedTests();
}
