import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:flutter/material.dart';

/// Says that a merge is not finished, and finishes or aborts it.
class const MergeBanner({
  super.key,
  required final MobileGitIntegrationSnapshot state,
  required final bool enabled,
  required final VoidCallback onFinish,
  required final VoidCallback onAbort,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    color: AleraTokens.surfaceElevated,
    padding: const EdgeInsets.all(AleraTokens.space12),
    child: Column(
      crossAxisAlignment: .stretch,
      spacing: AleraTokens.space8,
      children: [
        Text(
          state.conflicts.isEmpty
              ? context.tr('A merge is waiting to be finished.')
              : context.tr(
                  'A merge has conflicts. Resolve and stage these files:\n{files}',
                  {'files': state.conflicts.join('\n')},
                ),
        ),
        Row(
          spacing: AleraTokens.space8,
          children: [
            FilledButton(
              onPressed: enabled ? onFinish : null,
              child: const Tr('Finish Merge'),
            ),
            TextButton(
              onPressed: enabled ? onAbort : null,
              child: const Tr('Abort Merge'),
            ),
          ],
        ),
      ],
    ),
  );
}
