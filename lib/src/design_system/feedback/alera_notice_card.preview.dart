import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/alera_preview.dart';
import 'package:alera/src/design_system/feedback/alera_notice_card.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:flutter/material.dart';

@AleraPreview(name: 'Notice cards', group: 'Notice', size: Size(440, 380))
Widget aleraNoticeCardPreview() => Column(
  mainAxisSize: .min,
  spacing: AleraTokens.space12,
  children: <Widget>[
    AleraNoticeCard(
      icon: AleraIcons.updateAvailable,
      iconColor: AleraTokens.accent,
      message: 'Update 1.2.3 is ready to install.',
      detail: 'Alera will close and open again. Save your edits first.',
      actions: <Widget>[
        TextButton(onPressed: () {}, child: const Text('Close')),
        FilledButton(
          onPressed: () {},
          child: const Text('Install and Restart'),
        ),
      ],
    ),
    const AleraNoticeCard(
      icon: AleraIcons.downloading,
      iconColor: AleraTokens.accent,
      message: 'Downloading update 1.2.3.',
      detail: '42%',
      busy: true,
      progress: 0.42,
    ),
  ],
);
