import 'package:alera_management_ui/alera_shared_surfaces.dart';
import 'package:flutter/material.dart';

import '../../app/localization/mobile_localizations.dart';
import '../../app/theme/alera_tokens.dart';

class AleraMessageEditor extends StatelessWidget {
  const AleraMessageEditor({
    super.key,
    required this.text,
    required this.onSave,
    this.restartsHistory = false,
    this.attachmentCount = 0,
  });

  final String text;
  final Future<String?> Function(String text) onSave;
  final bool restartsHistory;
  final int attachmentCount;

  @override
  Widget build(BuildContext context) => AleraMessageEditorSurface(
    text: text,
    onSave: onSave,
    title: mobileText(context, 'Edit Message'),
    messageLabel: mobileText(context, 'Message'),
    cancelLabel: mobileText(context, 'Cancel'),
    savingLabel: mobileText(context, 'Saving'),
    saveMessageLabel: mobileText(context, 'Save Message'),
    saveAndRestartLabel: mobileText(context, 'Save And Restart'),
    textResolver: (context, value) => mobileText(context, value),
    saveErrorMessage:
        'The message could not be saved. Your edit is still here.',
    errorColor: AleraTokens.error,
    restartNoticeSpacing: AleraTokens.space12,
    errorSpacing: AleraTokens.space8,
    attachmentCount: attachmentCount,
    attachmentNotice: attachmentCount > 0
        ? mobileText(
            context,
            attachmentCount == 1
                ? '{count} attachment will be preserved.'
                : '{count} attachments will be preserved.',
            {'count': attachmentCount},
          )
        : null,
    restartNotice: restartsHistory
        ? mobileText(
            context,
            'Saving stops the active turn and replaces this message and all later responses. Files and actions already performed are not undone. Queued messages remain paused.',
          )
        : null,
    restartsHistory: restartsHistory,
  );
}
