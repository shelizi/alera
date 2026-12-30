import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/forms/alera_setting_row.dart';
import 'package:alera/src/design_system/layout/alera_settings_group.dart';
import 'package:alera/src/features/account/application/account_devices_controller.dart';
import 'package:alera/src/features/account/domain/account_device.dart';
import 'package:alera/src/features/account/presentation/account_device_review.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Approves and turns off the browsers, phones and desktops of the account.
class const AccountDevicesGroup({super.key}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final devices = ref.watch(accountDevicesControllerProvider);
    final report = devices.value;
    return AleraSettingsGroup(
      title: 'Devices',
      description: 'The first desktop of an account is approved on its own. Approve every other device here.',
      children: <Widget>[
        if (devices.error case final error?)
          Text('$error')
        else if (report == null)
          Text(context.tr('Loading devices.'))
        else if (!report.approved)
          AleraSettingRow(
            title: 'This Desktop Needs Approval',
            description:
                '${context.tr('Approve it on a desktop that is already approved, or ask the administrator to reset the device approvals.')}\n${report.fingerprint}',
            child: const SizedBox.shrink(),
          )
        else ...<Widget>[
          for (final device in report.devices)
            if (!device.approved) _row(context, ref, report, device),
          for (final device in report.devices)
            if (device.approved) _row(context, ref, report, device),
        ],
      ],
    );
  }

  Widget _row(
    BuildContext context,
    WidgetRef ref,
    AccountDeviceReport report,
    AccountDevice device,
  ) {
    final own = report.isThisDesktop(device);
    final state = own
        ? 'This desktop'
        : device.awaitsApproval
        ? 'Waiting for approval'
        : !device.approved
        ? 'Has not finished signing in'
        : device.online
        ? 'Online'
        : 'Approved';
    final unknown = context.tr('Unknown');
    final ip = device.lastIp ?? unknown;
    final added = device.createdAt == null
        ? unknown
        : formatAccountDeviceTimestamp(device.createdAt!);
    final lastConnected = device.lastSeenAt == null
        ? unknown
        : formatAccountDeviceTimestamp(device.lastSeenAt!);
    final metadata =
        '${context.tr('IP')}: $ip · '
        '${context.tr('Added')}: $added · '
        '${context.tr('Last connected')}: $lastConnected';
    void review(AccountDeviceAction action) =>
        reviewAccountDevice(context, ref, device, action);
    return AleraSettingRow(
      title: device.name,
      description: [
        '${context.tr(device.platform.label)} · ${context.tr(state)}',
        metadata,
        if (device.awaitsApproval) device.fingerprint!,
      ].join('\n'),
      child: Wrap(
        alignment: .end,
        spacing: AleraTokens.space8,
        runSpacing: AleraTokens.space6,
        children: <Widget>[
          if (device.awaitsApproval)
            FilledButton(
              onPressed: () => review(.approve),
              child: Text(context.tr('Approve')),
            ),
          if (device.approved && !own)
            OutlinedButton(
              onPressed: () => review(.disable),
              child: Text(context.tr('Turn Off Access')),
            ),
          // Removal is permanent for a device id, and a desktop keeps its id.
          if (device.platform != .desktop)
            TextButton(
              onPressed: () => review(.remove),
              child: Text(context.tr('Remove')),
            ),
        ],
      ),
    );
  }
}
