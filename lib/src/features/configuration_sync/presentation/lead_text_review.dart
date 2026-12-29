import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/forms/alera_checkbox.dart';
import 'package:alera/src/features/configuration_sync/domain/lead_settings_review.dart';
import 'package:flutter/material.dart';

/// The whole text that would be uploaded, with what may not belong there. The
/// user can change it, keep it back or upload it anyway.
class const LeadTextReview({
  super.key,
  required final LeadSettingsSyncState state,
  required final ValueChanged<String> onEdit,
  required final VoidCallback onCheck,
  required final ValueChanged<bool> onShare,
}) extends StatefulWidget {
  @override
  State<LeadTextReview> createState() => _LeadTextReviewState();
}

class _LeadTextReviewState extends State<LeadTextReview> {
  late final _text = TextEditingController(text: widget.state.purposeText);

  /// The Host counts UTF-16 units and refuses more.
  static const _maxLength = 500;

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  static String _finding(LeadTextFindingKind kind) => switch (kind) {
    .secret => 'Line {line} may hold a key or a password: {text}',
    .urlPassword => 'Line {line} has an address with a password: {text}',
    .path => 'Line {line} names a folder of this computer: {text}',
  };

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final state = widget.state;
    final purpose = state.review.purpose;
    final findings = purpose?.findings ?? const [];
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.all(AleraTokens.space12),
        child: Column(
          crossAxisAlignment: .stretch,
          spacing: AleraTokens.space8,
          children: [
            Text(
              context.tr('Text To Upload'),
              style: theme.textTheme.titleSmall,
            ),
            Text(
              context.tr('Your server and its backups can read this text.'),
              key: const Key('lead-text-warning'),
            ),
            TextField(
              key: const Key('lead-text'),
              controller: _text,
              enabled: !state.busy,
              minLines: 3,
              maxLines: null,
              maxLength: _maxLength,
              onChanged: widget.onEdit,
            ),
            if (state.needsCheck) ...[
              Text(context.tr('The text changed. Check it before you go on.')),
              Align(
                alignment: AlignmentDirectional.centerStart,
                child: OutlinedButton(
                  key: const Key('lead-text-check'),
                  onPressed: state.busy ? null : widget.onCheck,
                  child: Text(context.tr('Check The Text')),
                ),
              ),
            ] else
              for (final finding in findings)
                Text(
                  context.trTemplate(_finding(finding.kind), {
                    'line': '${finding.line}',
                    'text': finding.excerpt,
                  }),
                  style: TextStyle(color: theme.colorScheme.error),
                ),
            if (purpose != null && !purpose.sharedBefore)
              Text(
                context.tr(
                  'These instructions were only a note on this computer so far. Uploading them also gives them to the Agent.',
                ),
              ),
            AleraCheckbox(
              key: const Key('lead-text-share'),
              value: state.sharePurpose,
              enabled: !state.busy && !state.needsCheck,
              label: 'Upload These Instructions',
              onChanged: widget.onShare,
            ),
          ],
        ),
      ),
    );
  }
}
