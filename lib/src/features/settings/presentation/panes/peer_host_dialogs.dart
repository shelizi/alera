import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/layout/alera_dialog.dart';
import 'package:alera/src/features/peer_access/domain/peer_host.dart';
import 'package:flutter/material.dart';

/// The asking side's half of the comparison. Only an explicit answer closes it,
/// and anything but a match counts as no.
Future<bool> comparePeerDigits(BuildContext context, PeerPairingAsk ask) async {
  final agreed = await showDialog<bool>(
    context: context,
    barrierDismissible: false,
    builder: (dialog) {
      final theme = Theme.of(dialog);
      return AleraDialog(
        maxWidth: 420,
        child: Padding(
          padding: const EdgeInsets.all(AleraTokens.space20),
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .start,
            children: <Widget>[
              Text(
                dialog.tr('Compare The Six Digits'),
                style: theme.textTheme.titleMedium,
              ),
              const SizedBox(height: AleraTokens.space12),
              Text(
                dialog.trTemplate(
                  '{name} shows six digits under Pairing Requests. Continue only when both computers show the same ones, and approve there too.',
                  <String, String>{'name': ask.name},
                ),
                style: theme.textTheme.bodyMedium?.copyWith(
                  color: AleraTokens.foregroundMuted,
                ),
              ),
              const SizedBox(height: AleraTokens.space12),
              SelectableText(
                ask.code,
                style: AleraTokens.monoStyle.copyWith(
                  fontSize: 24,
                  color: AleraTokens.foreground,
                  letterSpacing: 4,
                ),
              ),
              const SizedBox(height: AleraTokens.space20),
              Row(
                children: <Widget>[
                  Expanded(
                    child: TextButton(
                      onPressed: () => Navigator.of(dialog).pop(false),
                      child: Text(dialog.tr('They Do Not Match')),
                    ),
                  ),
                  const SizedBox(width: AleraTokens.space8),
                  Expanded(
                    child: FilledButton(
                      onPressed: () => Navigator.of(dialog).pop(true),
                      child: Text(dialog.tr('They Match')),
                    ),
                  ),
                ],
              ),
            ],
          ),
        ),
      );
    },
  );
  return agreed == true;
}
