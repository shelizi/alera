import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/features/updater/application/update_controller.dart';
import 'package:alera/src/features/updater/application/update_notice_controller.dart';
import 'package:alera/src/features/updater/application/update_providers.dart';
import 'package:alera/src/features/updater/domain/alera_update.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Mounts the recurring update check and announces what it finds.
///
/// The recurring check runs with nobody looking at Settings, so without this it
/// would change state no surface ever reports. Each version is announced once:
/// a toast every fifteen minutes for a release the user already declined would
/// be noise, and the Application settings pane keeps showing the status.
///
/// An update Alera can install by itself gets the notice of
/// [AleraUpdateNoticeController], which stays and carries the install action.
/// Any other update is only a toast, because a button here could not install it.
class const UpdateAvailabilityWatch({super.key, required final Widget child})
    extends ConsumerStatefulWidget {
  @override
  ConsumerState<UpdateAvailabilityWatch> createState() =>
      _UpdateAvailabilityWatchState();
}

class _UpdateAvailabilityWatchState
    extends ConsumerState<UpdateAvailabilityWatch> {
  String? _announcedVersion;

  @override
  Widget build(BuildContext context) {
    ref.watch(aleraUpdateCheckSchedulerProvider);
    // Keeps the notice listening before the first check finishes.
    ref.listen(aleraUpdateNoticeControllerProvider, (_, _) {});
    ref.listen<AleraUpdateState>(aleraUpdateControllerProvider, (
      previous,
      next,
    ) {
      _announce(next);
    });
    return widget.child;
  }

  void _announce(AleraUpdateState state) {
    if (state.status != AleraUpdateStatus.manualDownloadRequired) {
      return;
    }
    final version = state.latest?.version.trim();
    if (version == null || version.isEmpty || version == _announcedVersion) {
      return;
    }
    _announcedVersion = version;
    final message = state.message?.trim();
    if (message == null || message.isEmpty) {
      return;
    }
    AleraToast.show(context, message: message, tone: .info);
  }
}
