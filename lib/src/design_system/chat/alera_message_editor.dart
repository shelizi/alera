import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera_management_ui/alera_shared_surfaces.dart';
import 'package:flutter/material.dart';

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
    title: context.tr('Edit Message'),
    messageLabel: context.tr('Message'),
    cancelLabel: context.tr('Cancel'),
    savingLabel: context.tr('Saving'),
    saveMessageLabel: context.tr('Save Message'),
    saveAndRestartLabel: context.tr('Save And Restart'),
    textResolver: (context, value) => context.tr(value),
    saveErrorMessage:
        'The message could not be saved. Your edit is still here.',
    errorColor: AleraTokens.error,
    restartNoticeSpacing: AleraTokens.space12,
    errorSpacing: AleraTokens.space8,
    attachmentCount: attachmentCount,
    attachmentNotice: attachmentCount > 0
        ? context.tr(
            '$attachmentCount attached ${attachmentCount == 1 ? 'item' : 'items'} will be preserved.',
          )
        : null,
    restartNotice: restartsHistory
        ? context.tr(
            'Saving stops the active turn and replaces this message and all later responses. Files and actions already performed are not undone. Queued messages remain paused.',
          )
        : null,
    restartsHistory: restartsHistory,
  );
}
