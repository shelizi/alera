import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/localization/language_choice.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/version/presentation/version_info.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/host_settings.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_command.dart';
import 'package:alera_web/src/features/workbench/presentation/agent_alert_settings.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Settings of the Host and of this browser, and the version and keyboard
/// shortcuts of this page.
class const HostSettingsDialog({
  super.key,
  required final String runtimeId,
  required final String hostName,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<HostSettingsDialog> createState() => _HostSettingsDialogState();
}

class _HostSettingsDialogState extends ConsumerState<HostSettingsDialog> {
  static const _archiveDays = [0, 7, 14, 30, 60, 90];

  bool _busy = false;

  Future<void> _change(Map<String, Object?> patch) async {
    setState(() => _busy = true);
    try {
      await ref
          .read(hostSettingsProvider(widget.runtimeId).notifier)
          .change(patch);
    } on Object catch (error) {
      if (mounted) showError(context, error);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(context.tr('Settings of {host}', {'host': widget.hostName})),
    scrollable: true,
    content: SizedBox(
      width: AleraWebTokens.paletteWidth,
      child: Column(
        crossAxisAlignment: .stretch,
        spacing: AleraTokens.space8,
        children: [
          _title('General'),
          ..._general(),
          if (ref.watch(hostConnectionProvider(widget.runtimeId)).value
              case final client?)
            ManagementReportDelaySettings(
              key: ObjectKey(client),
              client: ManagementAgentClient.mobile(
                (type, payload, timeout) =>
                    client.request(type, payload, timeout),
              ),
            ),
          _title('Language'),
          const LanguageChoice(),
          _title('Notifications in This Browser'),
          const AgentAlertSettings(),
          _title('Version'),
          VersionInfo(runtimeId: widget.runtimeId),
          // A finger has no use for the list, so it takes one line there.
          if (isTouchDevice)
            ExpansionTile(
              tilePadding: EdgeInsets.zero,
              shape: const Border(),
              title: Tr(
                'Keyboard Shortcuts',
                style: Theme.of(context).textTheme.titleSmall,
              ),
              children: _shortcuts(),
            )
          else ...[
            _title('Keyboard Shortcuts'),
            ..._shortcuts(),
          ],
        ],
      ),
    ),
    actions: [
      FilledButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Tr('Done'),
      ),
    ],
  );

  List<Widget> _shortcuts() => [
    for (final command in WorkbenchCommand.values)
      if (command.shortcut(defaultTargetPlatform) case final shortcut?)
        Row(
          children: [
            Expanded(child: Tr(command.label)),
            Text(
              shortcut,
              style: const TextStyle(color: AleraTokens.foregroundMuted),
            ),
          ],
        ),
  ];

  Widget _title(String title, {Widget? trailing}) => Padding(
    padding: const EdgeInsets.only(top: AleraTokens.space8),
    child: Row(
      children: [
        Expanded(
          child: Tr(title, style: Theme.of(context).textTheme.titleSmall),
        ),
        ?trailing,
      ],
    ),
  );

  List<Widget> _general() {
    final settings = ref.watch(hostSettingsProvider(widget.runtimeId));
    if (settings.error case final error? when !settings.isLoading) {
      return [Tr(errorText(error))];
    }
    final value = settings.value;
    if (value == null) {
      return [
        settings.isLoading
            ? const LinearProgressIndicator()
            : const Tr('This Host does not share its settings.'),
      ];
    }
    final days = value.autoArchiveWorkspacesAfterDays;
    Widget toggle(String title, String key, {required bool value}) =>
        SwitchListTile(
          contentPadding: EdgeInsets.zero,
          title: Tr(title),
          value: value,
          onChanged: _busy ? null : (on) => unawaited(_change({key: on})),
        );
    return [
      toggle(
        'Confirm Project Removal',
        'confirmProjectRemoval',
        value: value.confirmProjectRemoval,
      ),
      toggle(
        'Confirm Workspace Removal',
        'confirmWorkspaceRemoval',
        value: value.confirmWorkspaceRemoval,
      ),
      if (days != null)
        ListTile(
          contentPadding: EdgeInsets.zero,
          title: const Tr('Archive Unused Workspaces'),
          trailing: DropdownButton<int>(
            value: days,
            underline: const SizedBox.shrink(),
            onChanged: _busy
                ? null
                : (days) => unawaited(
                    _change({'autoArchiveWorkspacesAfterDays': days}),
                  ),
            items: [
              for (final choice in {..._archiveDays, days})
                DropdownMenuItem(
                  value: choice,
                  child: Text(
                    choice == 0
                        ? context.tr('Never')
                        : context.tr('After {count} Days', {'count': choice}),
                  ),
                ),
            ],
          ),
        ),
    ];
  }
}
