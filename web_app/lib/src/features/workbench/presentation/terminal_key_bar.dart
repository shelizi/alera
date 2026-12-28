import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:xterm2/xterm.dart';

/// Keys that the keyboard of a phone lacks, as in the mobile app, below a
/// terminal. While text is selected its end copies it, otherwise it shows or
/// hides the keyboard.
class const TerminalKeyBar({
  super.key,
  required final TerminalController controller,
  required final ValueChanged<List<int>> onKey,
  required final ValueChanged<String> onPaste,
  required final Future<void> Function() onCopy,
  required final VoidCallback onKeyboard,
}) extends StatelessWidget {
  Future<void> _paste(BuildContext context) async {
    try {
      final data = await Clipboard.getData(Clipboard.kTextPlain);
      if (data?.text case final text? when text.isNotEmpty) onPaste(text);
    } on Object {
      if (context.mounted) {
        showError(
          context,
          StateError('The browser does not allow reading the clipboard.'),
        );
      }
    }
  }

  @override
  Widget build(BuildContext context) => DecoratedBox(
    position: .foreground,
    decoration: const BoxDecoration(
      border: Border(top: BorderSide(color: AleraTokens.borderSubtle)),
    ),
    child: ListenableBuilder(
      listenable: controller,
      builder: (context, _) => TerminalAccessoryBar(
        keys: builtInTerminalAccessoryKeys,
        onKey: onKey,
        onAction: (action) => switch (action) {
          .paste => _paste(context),
        },
        trailing: controller.selection == null
            ? IconAction(
                tooltip: 'Show or Hide Keyboard',
                icon: LucideIcons.keyboard,
                size: AleraWebTokens.phoneButtonSize,
                iconSize: AleraTokens.space20,
                onPressed: onKeyboard,
              )
            : IconAction(
                tooltip: 'Copy Selection',
                icon: LucideIcons.copy,
                size: AleraWebTokens.phoneButtonSize,
                iconSize: AleraTokens.space20,
                onPressed: () => unawaited(onCopy()),
              ),
      ),
    ),
  );
}
