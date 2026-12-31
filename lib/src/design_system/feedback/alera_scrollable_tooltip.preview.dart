import 'package:alera/src/design_system/alera_preview.dart';
import 'package:alera/src/design_system/feedback/alera_scrollable_tooltip.dart';
import 'package:flutter/material.dart';

@AleraPreview(name: 'Short and long', group: 'Tooltip', size: Size(520, 640))
Widget aleraScrollableTooltipPreview() => Column(
  mainAxisSize: MainAxisSize.min,
  children: <Widget>[
    const AleraScrollableTooltip(
      message: 'Codex · Working',
      child: Text('Short Message'),
    ),
    AleraScrollableTooltip(
      message: List<String>.generate(
        60,
        (index) => 'Progress line ${index + 1}',
      ).join('\n'),
      child: const Text('Long Message'),
    ),
  ],
);
