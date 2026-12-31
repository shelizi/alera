import 'package:alera_management_ui/alera_shared_surfaces.dart'
    show AleraHistoryEditStatusSurface;
import 'package:alera_shared/history_edit_status.dart';
import 'package:flutter/material.dart';

import '../../app/localization/mobile_localizations.dart';
import '../../app/theme/alera_tokens.dart';

class AleraHistoryEditStatus extends StatelessWidget {
  const AleraHistoryEditStatus({
    super.key,
    required this.phase,
    this.error,
    this.onRetry,
  });
  final String phase;
  final String? error;
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) {
    if (phase == 'completed') return const SizedBox.shrink();
    return AleraHistoryEditStatusSurface(
      phase: phase,
      message: mobileText(context, historyEditStatusMessage(phase)),
      retryLabel: mobileText(
        context,
        historyEditStatusRetryLabel(phase),
      ),
      error: error,
      onRetry: onRetry,
      padding: const EdgeInsets.all(AleraTokens.space8),
      errorColor: AleraTokens.error,
    );
  }
}
