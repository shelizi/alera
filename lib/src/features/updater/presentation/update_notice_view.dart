import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/feedback/alera_notice_card.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/updater/application/update_notice_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Offers an available update and follows its installation.
class const UpdateNoticeView({super.key}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final notice = ref.watch(aleraUpdateNoticeControllerProvider);
    if (notice == null) {
      return const SizedBox.shrink();
    }
    final controller = ref.read(aleraUpdateNoticeControllerProvider.notifier);
    final version = notice.version;
    final failed = notice.phase == AleraUpdateNoticePhase.failed;
    final (icon, message, detail) = switch (notice.phase) {
      .ready => (
        AleraIcons.updateAvailable,
        'Update $version is ready to install.',
        'Alera will close and open again. Save your edits first.',
      ),
      .preparing => (AleraIcons.sync, 'Checking for updates.', null),
      .downloading => (
        AleraIcons.downloading,
        'Downloading update $version.',
        '${(notice.progress * 100).floor()}%',
      ),
      .applying => (
        AleraIcons.sync,
        'Installing update $version. Alera will restart.',
        null,
      ),
      .restarting => (
        AleraIcons.restart,
        'Update handoff complete. Alera will restart shortly.',
        null,
      ),
      .failed => (
        AleraIcons.error,
        'Update $version was not installed.',
        notice.failure,
      ),
    };
    return AleraNoticeCard(
      icon: icon,
      iconColor: failed ? AleraTokens.error : AleraTokens.accent,
      message: context.tr(message),
      detail: detail == null ? null : context.tr(detail),
      busy: switch (notice.phase) {
        .preparing || .downloading || .applying => true,
        .ready || .restarting || .failed => false,
      },
      progress: notice.phase == .downloading ? notice.progress : null,
      actions: <Widget>[
        if (notice.phase != .applying)
          TextButton(
            onPressed: controller.dismiss,
            child: Text(
              context.tr(
                notice.phase == .downloading || notice.phase == .preparing
                    ? 'Hide'
                    : 'Close',
              ),
            ),
          ),
        if (notice.phase == .ready || failed)
          FilledButton(
            onPressed: () => unawaited(controller.install()),
            child: Text(
              context.tr(failed ? 'Try Again' : 'Install and Restart'),
            ),
          ),
      ],
    );
  }
}
