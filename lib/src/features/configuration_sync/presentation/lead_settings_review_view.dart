import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/configuration_sync/presentation/lead_settings_values.dart';
import 'package:alera/src/features/configuration_sync/presentation/lead_text_review.dart';
import 'package:alera/src/design_system/forms/alera_checkbox.dart';
import 'package:alera/src/features/configuration_sync/domain/lead_settings_review.dart';
import 'package:flutter/material.dart';

/// The lead and group chat settings of this computer beside the ones on the
/// server. Nothing leaves or changes before one of the last buttons.
class const LeadSettingsReviewView({
  super.key,
  required final LeadSettingsSyncState state,
  required final VoidCallback onRefresh,
  required final VoidCallback onHistory,
  required final ValueChanged<int> onRestore,
  required final VoidCallback onRetry,
  required final void Function(String id, LeadSettingsSide side) onChoice,
  required final void Function(String id, bool confirmed) onConfirm,
  required final ValueChanged<String> onEditPurpose,
  required final VoidCallback onCheckPurpose,
  required final ValueChanged<bool> onSharePurpose,
  required final ValueChanged<bool> onApply,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final review = state.review;
    if (!review.supported) {
      return Text(
        context.tr(
          'Your server is too old for the lead settings. Update it to synchronize them. Everything else is still synchronized.',
        ),
        key: const Key('lead-settings-old-server'),
        style: TextStyle(color: theme.colorScheme.error),
      );
    }
    return Column(
      crossAxisAlignment: .stretch,
      spacing: AleraTokens.space12,
      children: [
        Text(
          context.tr(
            'The name, instructions, picture, pin and Agent of the lead and the settings of the group chat. Conversations, memory, folders and sign-ins stay on this computer.',
          ),
        ),
        Wrap(
          spacing: AleraTokens.space8,
          runSpacing: AleraTokens.space8,
          children: [
            OutlinedButton(
              onPressed: state.busy ? null : onRefresh,
              child: Text(context.tr('Review Changes')),
            ),
            OutlinedButton(
              onPressed: state.busy ? null : onHistory,
              child: Text(context.tr('History')),
            ),
            if (review.pending)
              OutlinedButton(
                onPressed: state.busy ? null : onRetry,
                child: Text(context.tr('Retry Pending Upload')),
              ),
          ],
        ),
        if (state.busy) const LinearProgressIndicator(),
        if (state.outcome case final outcome?)
          Text(
            context.tr(_outcome(outcome)),
            key: const Key('lead-settings-outcome'),
          ),
        if (state.error case final error?)
          SelectableText(
            context.tr(error),
            style: TextStyle(color: theme.colorScheme.error),
          ),
        Text(_version(context)),
        if (!review.hasLead)
          Text(
            context.tr(
              'This computer has no lead yet, so only the settings of the group chat are compared.',
            ),
          ),
        if (review.items.isEmpty)
          Text(context.tr('Everything is the same on both sides.')),
        for (final item in review.items) _item(context, item),
        if (_showsPurpose)
          LeadTextReview(
            key: ValueKey(review.stamp),
            state: state,
            onEdit: onEditPurpose,
            onCheck: onCheckPurpose,
            onShare: onSharePurpose,
          ),
        if (review.items.isNotEmpty) ...[
          Text(
            context.tr(
              'Only these settings change. A running answer ends first, and the lead reads new instructions with your next message.',
            ),
          ),
          Wrap(
            spacing: AleraTokens.space8,
            runSpacing: AleraTokens.space8,
            children: [
              FilledButton(
                key: const Key('lead-settings-apply'),
                onPressed: state.canApply ? () => onApply(false) : null,
                child: Text(context.tr('Apply To Device')),
              ),
              FilledButton(
                key: const Key('lead-settings-upload'),
                onPressed: state.canApply ? () => onApply(true) : null,
                child: Text(context.tr('Apply And Upload')),
              ),
            ],
          ),
        ],
        for (final version in state.history)
          ListTile(
            title: Text(
              '${context.tr('Version')} ${version.revision} • ${version.device}',
            ),
            trailing: TextButton(
              onPressed: state.busy ? null : () => onRestore(version.revision),
              child: Text(context.tr('Review')),
            ),
          ),
      ],
    );
  }

  bool get _showsPurpose =>
      state.review.purpose != null &&
      state.choices['purpose'] == LeadSettingsSide.local &&
      state.review.items.any((item) => item.id == 'purpose');

  static String _outcome(LeadSettingsOutcome outcome) => switch (outcome) {
    .uploaded => 'Saved on this computer and on your server.',
    .appliedOnly => 'Saved on this computer.',
    .waiting =>
      'Saved on this computer. The upload did not finish, so retry it.',
    .outdated => 'Saved on this computer, but another computer uploaded first. Review the changes again.',
  };

  String _version(BuildContext context) {
    final review = state.review;
    if (review.revision == null) {
      return context.tr('Nothing is on the server yet.');
    }
    final text = context.trTemplate('Version {revision} from {device}', {
      'revision': '${review.revision}',
      'device': review.deviceName ?? '',
    });
    if (review.revision == review.headRevision) return text;
    return '$text • ${context.tr('This is an older version.')}';
  }

  Widget _item(BuildContext context, LeadSettingsDifference item) {
    final theme = Theme.of(context);
    final shared = item.change == LeadSettingsChange.notShared
        ? context.tr('Not On The Server')
        : leadSettingsValue(context, item, LeadSettingsSide.shared);
    return Card(
      key: Key('lead-settings-${item.id}'),
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.all(AleraTokens.space12),
        child: Column(
          crossAxisAlignment: .stretch,
          spacing: AleraTokens.space8,
          children: [
            Text(
              context.tr(leadSettingsLabel(item.id)),
              style: theme.textTheme.titleSmall,
            ),
            Text(
              context.tr(_changed(item.change)),
              style: theme.textTheme.bodySmall,
            ),
            Row(
              crossAxisAlignment: .start,
              spacing: AleraTokens.space12,
              children: [
                _side(
                  context,
                  item,
                  LeadSettingsSide.local,
                  leadSettingsValue(context, item, LeadSettingsSide.local),
                ),
                _side(context, item, LeadSettingsSide.shared, shared),
              ],
            ),
            if (leadSettingsNote(context, item, state.review.agentInUse)
                case final note?)
              Text(note, style: theme.textTheme.bodySmall),
            if (state.needsConfirmation(item))
              AleraCheckbox(
                key: Key('lead-settings-confirm-${item.id}'),
                value: state.confirmed.contains(item.id),
                enabled: !state.busy,
                label: item.id == 'purpose'
                    ? 'Replace The Instructions On This Computer'
                    : 'Let The Lead Start Workers Without Asking',
                onChanged: (value) => onConfirm(item.id, value),
              ),
          ],
        ),
      ),
    );
  }

  static String _changed(LeadSettingsChange change) => switch (change) {
    .notShared => 'It was not uploaded yet.',
    .here => 'Changed on this computer.',
    .elsewhere => 'Changed on another computer.',
    .both => 'Both sides differ. Choose what to keep.',
  };

  Widget _side(
    BuildContext context,
    LeadSettingsDifference item,
    LeadSettingsSide side,
    String value,
  ) {
    final chosen = state.choices[item.id] == side;
    final label = switch ((side, item.change)) {
      (.local, _) => 'Keep This Computer',
      (_, .notShared) => 'Do Not Upload',
      _ => 'Use The Server',
    };
    return Expanded(
      child: Column(
        crossAxisAlignment: .start,
        spacing: AleraTokens.space4,
        children: [
          ChoiceChip(
            key: Key('lead-settings-${item.id}-${side.name}'),
            label: Text(context.tr(label)),
            selected: chosen,
            onSelected: state.busy ? null : (_) => onChoice(item.id, side),
          ),
          SelectableText(value),
        ],
      ),
    );
  }
}
