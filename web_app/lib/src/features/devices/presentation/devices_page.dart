import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Lets the account owner rename and turn off their own devices. Only a
/// desktop can approve one.
class const DevicesPage({super.key}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<DevicesPage> createState() => _DevicesPageState();
}

class _DevicesPageState extends ConsumerState<DevicesPage> {
  static const _listWidth = 640.0;

  bool _busy = false;

  /// The value to send with [action], or null when the user cancels.
  Future<String?> _ask(CloudDevice device, CloudDeviceAction action) async {
    if (action == .rename) {
      return askName(
        context,
        title: 'Rename Device',
        current: device.name,
        // Matches the limit in `cloud/src/relay/devices.rs`.
        maxLength: 64,
      );
    }
    final (title, message, label) = switch (action) {
      .remove => (
        context.tr('Remove {device}?', {'device': device.name}),
        'It is signed out. To use it again, sign in there and approve it as '
            'a new device.',
        'Remove',
      ),
      _ => (
        context.tr('Turn Off Access for {device}?', {'device': device.name}),
        'Its connections end within moments. You can approve it again later.',
        'Turn Off Access',
      ),
    };
    final confirmed = await confirmAction(
      context,
      title: title,
      message: message,
      action: label,
    );
    return confirmed ? '' : null;
  }

  Future<void> _run(CloudDevice device, CloudDeviceAction action) async {
    final value = await _ask(device, action);
    if (value == null || !mounted) return;
    setState(() => _busy = true);
    try {
      await ref
          .read(webAccountControllerProvider)
          ?.changeDevice(device, action, value: value);
    } on Object catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Tr(errorText(error))));
      }
    } finally {
      if (mounted) {
        ref
          ..invalidate(accountDevicesProvider)
          ..invalidate(onlineHostsProvider);
        setState(() => _busy = false);
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    ref.listen(webAccountControllerProvider, (_, session) {
      if (session == null) {
        Navigator.of(context).popUntil((route) => route.isFirst);
      }
    });
    final devices = ref.watch(accountDevicesProvider);
    void refresh() => ref.invalidate(accountDevicesProvider);
    return Scaffold(
      appBar: AppBar(
        title: const Tr('Manage Devices'),
        actions: [
          IconButton(
            tooltip: context.tr('Refresh'),
            onPressed: refresh,
            icon: const Icon(LucideIcons.refreshCw),
          ),
          const SizedBox(width: AleraTokens.space8),
        ],
      ),
      body: switch (devices) {
        AsyncValue(error: final error?) => AleraEmptyState(
          icon: LucideIcons.triangleAlert,
          message: error is AleraCloudException && error.statusCode == 404
              ? context.tr('Update the private server to manage devices here.')
              : context.tr(errorText(error)),
          action: FilledButton(onPressed: refresh, child: const Tr('Retry')),
        ),
        AsyncValue(value: final devices?) => _list(devices),
        _ => const Center(child: ManagementSpinner.indeterminate()),
      },
    );
  }

  Widget _list(List<CloudDevice> devices) {
    final sections = [
      ('Waiting for Approval', devices.where((d) => !d.approved)),
      ('Hosts', devices.where((d) => d.approved && d.isHost)),
      ('Browsers and Phones', devices.where((d) => d.approved && !d.isHost)),
    ];
    return Align(
      alignment: .topCenter,
      child: SizedBox(
        width: _listWidth,
        child: ListView(
          padding: AleraTokens.pagePadding,
          children: [
            for (final (title, items) in sections)
              if (items.isNotEmpty) ...[
                Padding(
                  padding: const EdgeInsets.symmetric(
                    vertical: AleraTokens.space8,
                  ),
                  child: Tr(
                    title,
                    style: Theme.of(context).textTheme.titleSmall,
                  ),
                ),
                for (final device in items) _card(device),
              ],
          ],
        ),
      ),
    );
  }

  Widget _card(CloudDevice device) {
    final own =
        !device.isHost &&
        device.id == ref.read(webAccountControllerProvider)?.identity.deviceId;
    final unknown = context.tr('Unknown');
    final ip = device.lastIp ?? unknown;
    final added = device.createdAt == null
        ? unknown
        : _formatDeviceTimestamp(device.createdAt!);
    final lastConnected = device.lastSeenAt == null
        ? unknown
        : _formatDeviceTimestamp(device.lastSeenAt!);
    final actions = <(CloudDeviceAction, String)>[
      (.rename, 'Rename'),
      if (!own && device.approved) (.disable, 'Turn Off Access'),
      if (!own && !device.isHost) (.remove, 'Remove'),
    ];
    final type = device.isHost
        ? 'Desktop'
        : device.isBrowser
        ? 'Browser'
        : 'Phone';
    final state = own
        ? 'This browser'
        : device.online
        ? 'Online'
        : device.publicKey == null
        ? 'Has not finished signing in'
        : !device.approved
        ? 'Approve it in the Alera desktop app'
        : 'Approved';
    final metadata =
        '${context.tr('IP')}: $ip · '
        '${context.tr('Added')}: $added · '
        '${context.tr('Last connected')}: $lastConnected';
    return Card(
      child: ListTile(
        leading: Icon(
          device.isHost
              ? LucideIcons.monitor
              : device.isBrowser
              ? LucideIcons.globe
              : LucideIcons.smartphone,
        ),
        title: Text(device.name),
        subtitle: Text('${context.tr(type)} · ${context.tr(state)}\n$metadata'),
        isThreeLine: true,
        trailing: PopupMenuButton<CloudDeviceAction>(
          tooltip: context.tr('Device Actions'),
          enabled: !_busy,
          icon: const Icon(LucideIcons.ellipsisVertical),
          onSelected: (action) => unawaited(_run(device, action)),
          itemBuilder: (_) => [
            for (final (action, label) in actions)
              PopupMenuItem(value: action, child: Tr(label)),
          ],
        ),
      ),
    );
  }
}

String _formatDeviceTimestamp(DateTime value) {
  final local = value.toLocal();
  final date =
      '${local.year}-${local.month.toString().padLeft(2, '0')}-'
      '${local.day.toString().padLeft(2, '0')}';
  final time =
      '${local.hour.toString().padLeft(2, '0')}:'
      '${local.minute.toString().padLeft(2, '0')}';
  return '$date $time';
}
