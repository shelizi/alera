import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:flutter/material.dart';

/// Says that a list is what was read last, while the Host is unreachable.
class const MobileOfflineListNotice({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Material(
    color: Theme.of(context).colorScheme.surfaceContainerHigh,
    child: Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space12,
        vertical: AleraTokens.spaceSm,
      ),
      child: MobileText(
        'Offline. Showing what was loaded before.',
        style: Theme.of(context).textTheme.bodySmall,
      ),
    ),
  );
}
