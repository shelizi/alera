import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/settings/presentation/mobile_language_tile.dart';
import 'package:alera_mobile/src/features/background_notices/presentation/background_notices_screen.dart';
import 'package:alera_mobile/src/features/configuration_sync/presentation/configuration_sync_screen.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/features/accounts/presentation/accounts_screen.dart';
import 'package:alera_mobile/src/features/diagnostics/presentation/diagnostics_screen.dart';
import 'package:alera_mobile/src/features/ai_dictation/presentation/mobile_ai_dictation_settings_screen.dart';
import 'package:alera_mobile/src/features/quotas/presentation/quota_hosts_settings_screen.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_keys_settings_screen.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_display_screen.dart';
import 'package:alera_mobile/src/features/settings/presentation/mobile_editor_settings_tile.dart';
import 'package:alera_mobile/src/features/settings/presentation/mobile_editor_autosave_tile.dart';
import 'package:alera_mobile/src/features/settings/presentation/mobile_editor_theme_tile.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

/// App-scoped settings (this phone). Host-portable settings stay under
/// [HostSettingsScreen].
class const AppSettingsScreen({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const MobileText('Settings')),
      body: SafeArea(
        child: ListView(
          padding: AleraTokens.pagePadding,
          children: <Widget>[
            const Card(child: MobileLanguageTile()),
            Card(
              child: ListTile(
                leading: const Icon(Icons.sync),
                title: const MobileText('Configuration Sync'),
                subtitle: const MobileText(
                  'Review, download and upload preferences',
                ),
                onTap: () => Navigator.of(context).push<void>(
                  MaterialPageRoute<void>(
                    builder: (_) => const ConfigurationSyncScreen(),
                  ),
                ),
              ),
            ),
            MobileText(
              'Account',
              style: Theme.of(context).textTheme.titleMedium,
            ),
            const SizedBox(height: AleraTokens.spaceSm),
            Card(
              child: ListTile(
                leading: const Icon(Icons.person_outline),
                title: const MobileText('Alera Accounts'),
                subtitle: const MobileText('Cloud identity and notifications'),
                trailing: const Icon(AleraIcons.chevronRight, size: 16),
                onTap: () => Navigator.of(context).push<void>(
                  MaterialPageRoute<void>(
                    builder: (_) => const AccountsScreen(),
                  ),
                ),
              ),
            ),
            if (defaultTargetPlatform == TargetPlatform.android ||
                defaultTargetPlatform == TargetPlatform.iOS) ...[
              const SizedBox(height: AleraTokens.spaceSm),
              Card(
                child: ListTile(
                  leading: const Icon(Icons.notifications_none),
                  title: MobileText(
                    defaultTargetPlatform == TargetPlatform.iOS
                        ? 'Notifications'
                        : 'Background Notifications',
                  ),
                  subtitle: MobileText(
                    defaultTargetPlatform == TargetPlatform.iOS
                        ? 'Hear from the group chat while Alera is open'
                        : 'Stay connected and hear from the group chat',
                  ),
                  trailing: const Icon(
                    AleraIcons.chevronRight,
                    size: AleraTokens.space16,
                  ),
                  onTap: () => Navigator.of(context).push<void>(
                    MaterialPageRoute<void>(
                      builder: (_) => const BackgroundNoticesScreen(),
                    ),
                  ),
                ),
              ),
            ],
            const SizedBox(height: AleraTokens.spaceXl),
            MobileText(
              'Terminal',
              style: Theme.of(context).textTheme.titleMedium,
            ),
            const SizedBox(height: AleraTokens.spaceSm),
            Card(
              child: ListTile(
                leading: const Icon(Icons.text_fields),
                title: const MobileText('Terminal Display'),
                subtitle: const MobileText(
                  'Font size, line spacing and margins',
                ),
                trailing: const Icon(AleraIcons.chevronRight, size: 16),
                onTap: () => Navigator.of(context).push<void>(
                  MaterialPageRoute(
                    builder: (_) => const MobileTerminalDisplayScreen(),
                  ),
                ),
              ),
            ),
            const SizedBox(height: AleraTokens.spaceSm),
            Card(
              child: ListTile(
                leading: const Icon(Icons.keyboard_outlined),
                title: const MobileText('Terminal Quick Keys'),
                subtitle: const MobileText('On this phone'),
                trailing: const Icon(AleraIcons.chevronRight, size: 16),
                onTap: () => Navigator.of(context).push<void>(
                  MaterialPageRoute<void>(
                    builder: (_) => const TerminalKeysSettingsScreen(),
                  ),
                ),
              ),
            ),
            const SizedBox(height: AleraTokens.spaceXl),
            MobileText(
              'Editor',
              style: Theme.of(context).textTheme.titleMedium,
            ),
            const SizedBox(height: AleraTokens.spaceSm),
            const Card(
              child: Column(
                children: [
                  MobileEditorSettingsTile(),
                  MobileEditorThemeTile(),
                  MobileEditorAutosaveTile(),
                ],
              ),
            ),
            const SizedBox(height: AleraTokens.spaceXl),
            MobileText('AI', style: Theme.of(context).textTheme.titleMedium),
            const SizedBox(height: AleraTokens.spaceSm),
            Card(
              child: ListTile(
                leading: const Icon(Icons.data_usage),
                title: const MobileText('Quota Hosts'),
                subtitle: const MobileText(
                  'Choose which hosts show quotas on Home',
                ),
                trailing: const Icon(
                  AleraIcons.chevronRight,
                  size: AleraTokens.space16,
                ),
                onTap: () => Navigator.of(context).push<void>(
                  MaterialPageRoute<void>(
                    builder: (_) => const QuotaHostsSettingsScreen(),
                  ),
                ),
              ),
            ),
            const SizedBox(height: AleraTokens.spaceSm),
            Card(
              child: ListTile(
                leading: const Icon(Icons.mic_none),
                title: const MobileText('AI Dictation'),
                subtitle: const MobileText('On this phone'),
                trailing: const Icon(AleraIcons.chevronRight, size: 16),
                onTap: () => Navigator.of(context).push<void>(
                  MaterialPageRoute<void>(
                    builder: (_) => const MobileAiDictationSettingsScreen(),
                  ),
                ),
              ),
            ),
            const SizedBox(height: AleraTokens.spaceXl),
            MobileText(
              'Diagnostics',
              style: Theme.of(context).textTheme.titleMedium,
            ),
            const SizedBox(height: AleraTokens.spaceSm),
            Card(
              child: ListTile(
                leading: const Icon(Icons.bug_report_outlined),
                title: const MobileText('Logs And Crash Reports'),
                subtitle: const MobileText('On this phone'),
                trailing: const Icon(AleraIcons.chevronRight, size: 16),
                onTap: () => Navigator.of(context).push<void>(
                  MaterialPageRoute<void>(
                    builder: (_) => const DiagnosticsScreen(),
                  ),
                ),
              ),
            ),
            const SizedBox(height: AleraTokens.spaceXl),
            MobileText('About', style: Theme.of(context).textTheme.titleMedium),
            const SizedBox(height: AleraTokens.spaceSm),
            Card(
              child: Padding(
                padding: AleraTokens.contentPadding,
                child: Column(
                  crossAxisAlignment: .start,
                  children: <Widget>[
                    Text(
                      'Alera',
                      style: Theme.of(context).textTheme.titleMedium,
                    ),
                    const SizedBox(height: AleraTokens.spaceXs),
                    MobileText(
                      'Mobile Companion',
                      style: Theme.of(context).textTheme.bodyMedium
                          ?.copyWith(color: AleraTokens.foregroundMuted),
                    ),
                    const SizedBox(height: AleraTokens.spaceSm),
                    MobileText(
                      'Pair with desktop hosts to manage workspaces, terminals, and agent quotas from this phone.',
                      style: Theme.of(context).textTheme.bodySmall
                          ?.copyWith(color: AleraTokens.foregroundMuted),
                    ),
                  ],
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
