import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/account/infra/browser_device_identity_store.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Lets the account owner approve, rename and turn off their own devices.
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
      .approve => (
        'Approve ${device.name}?',
        '${device.isHost ? 'Your approved devices will be able to use this Host.' : 'It will be able to use every approved Host of this account and manage devices.'} '
            'Approve it only if you just signed in there. If that device '
            'shows a key fingerprint, it must match this one.\n\n${_fingerprint(device)}',
        'Approve',
      ),
      .remove => (
        'Remove ${device.name}?',
        'It is signed out. To use it again, sign in there and approve it as '
            'a new device.',
        'Remove',
      ),
      _ => (
        'Turn Off Access for ${device.name}?',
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
    if (!confirmed) return null;
    return action == .approve ? device.publicKey : '';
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
            .showSnackBar(SnackBar(content: Text('$error')));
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

  static String _fingerprint(CloudDevice device) => switch (device.publicKey) {
    final key? => keyFingerprint(base64Url.decode(base64Url.normalize(key))),
    null => '',
  };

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
        title: const Text('Manage Devices'),
        actions: [
          IconButton(
            tooltip: 'Refresh',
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
              ? 'Update the private server to manage devices here.'
              : '$error',
          action: FilledButton(onPressed: refresh, child: const Text('Retry')),
        ),
        AsyncValue(value: final devices?) => _list(devices),
        _ => const Center(child: CircularProgressIndicator()),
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
                  child: Text(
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
    final seen = MaterialLocalizations.of(context)
        .formatShortDate(device.lastSeenAt.toLocal());
    final actions = <(CloudDeviceAction, String)>[
      (.rename, 'Rename'),
      if (!own && device.approved) (.disable, 'Turn Off Access'),
      if (!own && !device.isHost) (.remove, 'Remove'),
    ];
    return Card(
      child: ListTile(
        leading: Icon(
          device.isHost ? LucideIcons.monitor : LucideIcons.smartphone,
        ),
        title: Text(device.name),
        subtitle: Text(
          own
              ? 'This browser'
              : device.online
              ? 'Online'
              : device.publicKey == null
              ? 'Has not finished signing in'
              : 'Last used $seen',
        ),
        trailing: Row(
          mainAxisSize: .min,
          children: [
            if (!device.approved && device.publicKey != null)
              FilledButton(
                onPressed: _busy
                    ? null
                    : () => unawaited(_run(device, .approve)),
                child: const Text('Approve'),
              ),
            PopupMenuButton<CloudDeviceAction>(
              tooltip: 'Device Actions',
              enabled: !_busy,
              icon: const Icon(LucideIcons.ellipsisVertical),
              onSelected: (action) => unawaited(_run(device, action)),
              itemBuilder: (_) => [
                for (final (action, label) in actions)
                  PopupMenuItem(value: action, child: Text(label)),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
