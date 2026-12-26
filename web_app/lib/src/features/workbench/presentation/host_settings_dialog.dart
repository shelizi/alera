import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/host_settings.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_command.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Settings of the Host, what is left of the Agents' plans, and the keyboard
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
    title: Text('Settings of ${widget.hostName}'),
    scrollable: true,
    content: SizedBox(
      width: AleraWebTokens.paletteWidth,
      child: Column(
        crossAxisAlignment: .stretch,
        spacing: AleraTokens.space8,
        children: [
          _title('General'),
          ..._general(),
          _title(
            'Agent Quotas',
            trailing: IconAction(
              tooltip: 'Refresh Quotas',
              icon: LucideIcons.refreshCw,
              onPressed: ref
                  .read(agentQuotasProvider(widget.runtimeId).notifier)
                  .refresh,
            ),
          ),
          ..._quotas(),
          _title('Keyboard Shortcuts'),
          for (final command in WorkbenchCommand.values)
            if (command.shortcut(defaultTargetPlatform) case final shortcut?)
              Row(
                children: [
                  Expanded(child: Text(command.label)),
                  Text(
                    shortcut,
                    style: const TextStyle(color: AleraTokens.foregroundMuted),
                  ),
                ],
              ),
        ],
      ),
    ),
    actions: [
      FilledButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Text('Done'),
      ),
    ],
  );

  Widget _title(String title, {Widget? trailing}) => Padding(
    padding: const EdgeInsets.only(top: AleraTokens.space8),
    child: Row(
      children: [
        Expanded(
          child: Text(title, style: Theme.of(context).textTheme.titleSmall),
        ),
        ?trailing,
      ],
    ),
  );

  List<Widget> _general() {
    final settings = ref.watch(hostSettingsProvider(widget.runtimeId));
    if (settings.error case final error? when !settings.isLoading) {
      return [Text(errorText(error))];
    }
    final value = settings.value;
    if (value == null) {
      return [
        settings.isLoading
            ? const LinearProgressIndicator()
            : const Text('This Host does not share its settings.'),
      ];
    }
    final days = value.autoArchiveWorkspacesAfterDays;
    Widget toggle(String title, String key, {required bool value}) =>
        SwitchListTile(
          contentPadding: EdgeInsets.zero,
          title: Text(title),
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
          title: const Text('Archive Unused Workspaces'),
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
                  child: Text(choice == 0 ? 'Never' : 'After $choice Days'),
                ),
            ],
          ),
        ),
    ];
  }

  List<Widget> _quotas() {
    final quotas = ref.watch(agentQuotasProvider(widget.runtimeId));
    if (quotas.error case final error? when !quotas.isLoading) {
      return [Text(errorText(error))];
    }
    final snapshots = quotas.value?.snapshots ?? const [];
    final muted = Theme.of(context).textTheme.bodySmall
        ?.copyWith(color: AleraTokens.foregroundMuted);
    return [
      if (quotas.isLoading) const LinearProgressIndicator(),
      if (!quotas.isLoading && snapshots.isEmpty)
        const Text('This Host reports no quotas.'),
      for (final snapshot in snapshots) ...[
        Row(
          spacing: AleraTokens.space8,
          children: [
            AgentIdentityIcon(
              agentType: snapshot.provider,
              size: AleraTokens.space16,
              showTooltip: false,
              assetPackage: 'alera_mobile',
            ),
            Expanded(child: Text(snapshot.displayName, overflow: .ellipsis)),
          ],
        ),
        if (snapshot.error case final error?) Text(error, style: muted),
        for (final meter in [...snapshot.windows, ...snapshot.buckets])
          Row(
            spacing: AleraTokens.space8,
            children: [
              Expanded(child: Text(meter.label, style: muted)),
              Expanded(
                child: LinearProgressIndicator(value: meter.usedPercent / 100),
              ),
              Text(
                meter.displayValue ?? '${meter.remainingPercent.round()}% left',
                style: muted,
              ),
            ],
          ),
      ],
    ];
  }
}
