import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

class const Choice<T>(
  final T value,
  final String label, {
  final String? detail,
});

/// A list to choose one entry from. Pops the [Choice], so that a null value can
/// be told from closing the dialog.
class const ChoiceDialog<T>({
  super.key,
  required final String title,
  required final List<Choice<T>> choices,
  final T? current,
  final String? message,
}) extends StatelessWidget {
  static const _maxHeight = 360.0;

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Tr(title),
    content: SizedBox(
      width: AleraWebTokens.dialogWidth,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxHeight: _maxHeight),
        child: ListView(
          shrinkWrap: true,
          children: [
            if (message case final message?)
              Padding(
                padding: const EdgeInsets.only(bottom: AleraTokens.space12),
                child: Tr(message),
              ),
            if (choices.isEmpty) const Tr('There is nothing to choose from.'),
            for (final choice in choices)
              ListTile(
                contentPadding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.space8,
                ),
                title: Tr(choice.label, overflow: .ellipsis),
                subtitle: choice.detail == null
                    ? null
                    : Tr(choice.detail!, overflow: .ellipsis),
                trailing: current != null && choice.value == current
                    ? const Icon(LucideIcons.check, size: AleraTokens.space16)
                    : null,
                onTap: () => Navigator.of(context).pop(choice),
              ),
          ],
        ),
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Tr('Cancel'),
      ),
    ],
  );
}
