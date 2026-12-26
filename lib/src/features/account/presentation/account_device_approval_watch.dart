import 'dart:async';

import 'package:alera/src/features/account/application/account_devices_controller.dart';
import 'package:alera/src/features/account/domain/account_device.dart';
import 'package:alera/src/features/account/presentation/account_device_review.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Asks about each new device of the account once. One that is left for later
/// stays in the account settings.
class const AccountDeviceApprovalWatch({super.key, required final Widget child})
    extends ConsumerStatefulWidget {
  @override
  ConsumerState<AccountDeviceApprovalWatch> createState() =>
      _AccountDeviceApprovalWatchState();
}

class _AccountDeviceApprovalWatchState
    extends ConsumerState<AccountDeviceApprovalWatch> {
  final Set<String> _asked = <String>{};
  bool _asking = false;

  @override
  Widget build(BuildContext context) {
    ref.listen(accountDevicesControllerProvider, (_, next) {
      if (next.value case final report?) unawaited(_ask(report));
    });
    return widget.child;
  }

  Future<void> _ask(AccountDeviceReport report) async {
    if (_asking || !report.approved) return;
    _asking = true;
    try {
      for (final device in report.devices) {
        if (!device.awaitsApproval || !_asked.add(device.fingerprint!)) {
          continue;
        }
        if (!mounted) return;
        await reviewAccountDevice(
          context,
          ref,
          device,
          .approve,
          cancelLabel: 'Later',
        );
      }
    } finally {
      _asking = false;
    }
  }
}
