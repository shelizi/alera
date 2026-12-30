import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/features/account/application/account_devices_controller.dart';
import 'package:alera/src/features/account/domain/account_device.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Asks before [action] and reports a failure as a toast.
Future<void> reviewAccountDevice(
  BuildContext context,
  WidgetRef ref,
  AccountDevice device,
  AccountDeviceAction action, {
  String cancelLabel = 'Cancel',
}) async {
  final (title, message, label) = switch (action) {
    .approve => (
      'Approve Device',
      'Approve it only if you just signed in there and it shows the same key fingerprint. It will be able to use every approved desktop of this account.',
      'Approve',
    ),
    .disable => (
      'Turn Off Access',
      'Its connections end within moments. You can approve it again later.',
      'Turn Off Access',
    ),
    .remove => (
      'Remove Device',
      'It is signed out. To use it again, sign in there and approve it as a new device.',
      'Remove',
    ),
  };
  final controller = ref.read(accountDevicesControllerProvider.notifier);
  final unknown = context.tr('Unknown');
  final ip = device.lastIp ?? unknown;
  final added = device.createdAt == null
      ? unknown
      : formatAccountDeviceTimestamp(device.createdAt!);
  final lastConnected = device.lastSeenAt == null
      ? unknown
      : formatAccountDeviceTimestamp(device.lastSeenAt!);
  final metadata =
      '${context.tr('IP')}: $ip\n'
      '${context.tr('Added')}: $added\n'
      '${context.tr('Last connected')}: $lastConnected';
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (_) => AleraConfirmDialog(
      title: title,
      message: [
        '${context.tr(device.platform.label)}: ${device.name}',
        metadata,
        if (action == .approve) device.fingerprint ?? '',
        context.tr(message),
      ].join('\n\n'),
      confirmLabel: label,
      cancelLabel: cancelLabel,
      destructive: action == .remove,
    ),
  );
  if (confirmed != true) return;
  try {
    await controller.change(device, action);
  } on Object catch (error) {
    if (context.mounted) {
      AleraToast.show(context, message: '$error', tone: .error);
    }
  }
}
