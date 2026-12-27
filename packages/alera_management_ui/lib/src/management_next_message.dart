import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_localizations.dart';

/// Whether [key] writes the message that the Agent expects next, which stands
/// faintly in the empty composer. It is never sent by itself.
bool managementTakesNextMessage(LogicalKeyboardKey key) =>
    key == LogicalKeyboardKey.tab || key == LogicalKeyboardKey.arrowRight;

void managementWriteNextMessage(TextEditingController draft, String text) {
  draft.value = TextEditingValue(
    text: text,
    selection: TextSelection.collapsed(offset: text.length),
  );
}

/// A touch keyboard has neither Tab nor arrows.
class ManagementNextMessageButton extends StatelessWidget {
  const ManagementNextMessageButton({super.key, required this.onPressed});
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => IconButton(
    tooltip: managementText(context, 'Use Suggestion'),
    icon: const Icon(Icons.keyboard_tab, size: 18),
    onPressed: onPressed,
  );
}
