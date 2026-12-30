import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/badges/alera_badge.dart';
import 'package:alera/src/design_system/forms/alera_setting_row.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/layout/alera_settings_group.dart';
import 'package:alera/src/features/peer_access/domain/peer_access_status.dart';
import 'package:alera/src/features/settings/presentation/panes/peer_access_dialogs.dart';
import 'package:flutter/material.dart';

String formatPeerTimestamp(BuildContext context, DateTime? time) {
  if (time == null) {
    return context.tr('Never');
  }
  final local = time.toLocal();
  String two(int value) => value.toString().padLeft(2, '0');
  return '${local.year}-${two(local.month)}-${two(local.day)} '
      '${two(local.hour)}:${two(local.minute)}';
}

String formatPeerExpiry(BuildContext context, DateTime expiresAt) {
  final seconds = expiresAt.difference(DateTime.now()).inSeconds;
  if (seconds < 0) {
    return context.tr('Expired');
  }
  final time = seconds >= 60 ? '${seconds ~/ 60}m' : '${seconds}s';
  return context.trTemplate('Expires in {time}', <String, String>{
    'time': time,
  });
}

class const PeerAgentsGroup({
  super.key,
  required final PeerAccessStatus status,
  required final PeerAccessSettings draft,
  required final bool busy,
  required final ValueChanged<PeerAccessProfile> onToggleProfile,
  required final ValueChanged<PeerAccessProfile> onReviewProfileRisks,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return AleraSettingsGroup(
      title: 'Allowed Agents',
      description: 'Select which agent profiles other computers can run. Profiles that skip permission prompts require explicit confirmation for every listed risk.',
      children: <Widget>[
        if (status.profiles.isEmpty)
          AleraSettingRow(
            title: 'Allowed Agents',
            description: 'No agent profiles found.',
            child: const SizedBox.shrink(),
          )
        else
          for (final profile in status.profiles)
            _buildProfileRow(context, theme, profile),
      ],
    );
  }

  Widget _buildProfileRow(
    BuildContext context,
    ThemeData theme,
    PeerAccessProfile profile,
  ) {
    final agreedRisks = draft.profiles[profile.id];
    final selected = agreedRisks != null;
    final consentComplete =
        selected && isPeerProfileConsentComplete(profile, agreedRisks);
    final badge = !profile.hasRisks
        ? AleraBadge(
            label: context.tr('No Risks Reported'),
            foregroundColor: AleraTokens.success,
          )
        : selected && consentComplete
        ? AleraBadge(
            label: context.tr('Confirmed'),
            foregroundColor: AleraTokens.warning,
          )
        : selected
        ? AleraBadge(
            label: context.tr('Needs Confirmation'),
            foregroundColor: AleraTokens.error,
          )
        : null;
    return Padding(
      padding: const EdgeInsets.all(AleraTokens.space16),
      child: Column(
        crossAxisAlignment: .start,
        children: <Widget>[
          Row(
            crossAxisAlignment: .center,
            children: <Widget>[
              Checkbox(
                value: selected,
                onChanged: busy ? null : (_) => onToggleProfile(profile),
              ),
              const SizedBox(width: AleraTokens.space8),
              Expanded(
                child: Column(
                  crossAxisAlignment: .start,
                  children: <Widget>[
                    Wrap(
                      spacing: AleraTokens.space8,
                      runSpacing: AleraTokens.space4,
                      crossAxisAlignment: .center,
                      children: <Widget>[
                        Text(profile.name, style: theme.textTheme.bodyMedium),
                        AleraBadge(label: profile.agentType),
                        ?badge,
                      ],
                    ),
                    if (profile.hasRisks) ...<Widget>[
                      const SizedBox(height: AleraTokens.space4),
                      for (final risk in profile.risks)
                        Text(
                          '- ${peerRiskLabel(context, risk)}',
                          style: theme.textTheme.bodySmall?.copyWith(
                            color: AleraTokens.warning,
                          ),
                        ),
                    ],
                  ],
                ),
              ),
              if (selected && profile.hasRisks && !consentComplete) ...<Widget>[
                const SizedBox(width: AleraTokens.space8),
                OutlinedButton(
                  onPressed: busy ? null : () => onReviewProfileRisks(profile),
                  child: Text(context.tr('Review Risks')),
                ),
              ],
            ],
          ),
        ],
      ),
    );
  }
}

class const PeerPairingGroup({
  super.key,
  required final PeerPairingQuestion? question,
  required final bool busy,
  required final void Function(PeerPairingQuestion, bool) onAnswer,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final current = question;
    return AleraSettingsGroup(
      title: 'Pairing Requests',
      description: 'Confirm this six-digit code matches the requesting computer before approving.',
      children: <Widget>[
        if (current == null)
          AleraSettingRow(
            title: 'Pairing Requests',
            description: 'No pending pairing requests.',
            child: const SizedBox.shrink(),
          )
        else
          Padding(
            padding: const EdgeInsets.all(AleraTokens.space16),
            child: Column(
              crossAxisAlignment: .start,
              children: <Widget>[
                Row(
                  children: <Widget>[
                    const Icon(
                      AleraIcons.question,
                      size: AleraTokens.iconLg,
                      color: AleraTokens.warning,
                    ),
                    const SizedBox(width: AleraTokens.space8),
                    Expanded(
                      child: Text(
                        current.name,
                        style: theme.textTheme.titleSmall,
                      ),
                    ),
                    Text(
                      formatPeerExpiry(context, current.expiresAt),
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: AleraTokens.foregroundMuted,
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: AleraTokens.space12),
                Text(
                  context.tr('Verification Code'),
                  style: theme.textTheme.labelSmall?.copyWith(
                    color: AleraTokens.foregroundMuted,
                  ),
                ),
                const SizedBox(height: AleraTokens.space4),
                Text(
                  current.code,
                  style: AleraTokens.monoStyle.copyWith(
                    fontSize: 24,
                    color: AleraTokens.foreground,
                    letterSpacing: 4,
                  ),
                ),
                const SizedBox(height: AleraTokens.space12),
                Row(
                  children: <Widget>[
                    FilledButton(
                      onPressed: busy ? null : () => onAnswer(current, true),
                      child: Text(context.tr('Approve')),
                    ),
                    const SizedBox(width: AleraTokens.space8),
                    OutlinedButton(
                      onPressed: busy ? null : () => onAnswer(current, false),
                      child: Text(context.tr('Refuse')),
                    ),
                  ],
                ),
              ],
            ),
          ),
      ],
    );
  }
}

class const PeerSourcesGroup({
  super.key,
  required final List<PeerSource> sources,
  required final bool busy,
  required final ValueChanged<PeerSource> onLimitSource,
  required final ValueChanged<PeerSource> onRevokeSource,
  required final ValueChanged<PeerSource> onForgetSource,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return AleraSettingsGroup(
      title: 'Approved Computers',
      description: 'Accept work from other Alera computers on your account.',
      children: <Widget>[
        if (sources.isEmpty)
          AleraSettingRow(
            title: 'Approved Computers',
            description: 'No approved computers yet.',
            child: const SizedBox.shrink(),
          )
        else
          for (final source in sources) _buildSourceRow(context, theme, source),
      ],
    );
  }

  Widget _buildSourceRow(
    BuildContext context,
    ThemeData theme,
    PeerSource source,
  ) {
    final (stateLabel, stateColor) = switch (source.state) {
      PeerSourceState.allowed => ('Allowed', AleraTokens.success),
      PeerSourceState.keyChanged => ('Key Changed', AleraTokens.warning),
      PeerSourceState.revoked => ('Revoked', AleraTokens.error),
    };
    final projectsSummary = source.projectIds == null
        ? context.tr('All allowed projects')
        : context.trTemplate('{count} project(s)', <String, String>{
            'count': source.projectIds!.length.toString(),
          });
    final agentsSummary = source.profileIds == null
        ? context.tr('All allowed agents')
        : context.trTemplate('{count} agent(s)', <String, String>{
            'count': source.profileIds!.length.toString(),
          });
    final approvedText = context.trTemplate(
      'Approved: {time}',
      <String, String>{'time': formatPeerTimestamp(context, source.approvedAt)},
    );
    final seenText = context.trTemplate('Last seen: {time}', <String, String>{
      'time': formatPeerTimestamp(context, source.lastSeenAt),
    });
    return Padding(
      padding: const EdgeInsets.all(AleraTokens.space16),
      child: Row(
        crossAxisAlignment: .center,
        children: <Widget>[
          Expanded(
            child: Column(
              crossAxisAlignment: .start,
              children: <Widget>[
                Wrap(
                  spacing: AleraTokens.space8,
                  runSpacing: AleraTokens.space4,
                  crossAxisAlignment: .center,
                  children: <Widget>[
                    Text(source.name, style: theme.textTheme.bodyMedium),
                    AleraBadge(
                      label: context.tr(stateLabel),
                      foregroundColor: stateColor,
                    ),
                  ],
                ),
                const SizedBox(height: AleraTokens.space4),
                Text(
                  '$projectsSummary · $agentsSummary',
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: AleraTokens.foregroundMuted,
                  ),
                ),
                const SizedBox(height: AleraTokens.space2),
                Text(
                  '$approvedText · $seenText',
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: AleraTokens.foregroundFaint,
                  ),
                ),
              ],
            ),
          ),
          const SizedBox(width: AleraTokens.space8),
          Wrap(
            spacing: AleraTokens.space8,
            children: <Widget>[
              OutlinedButton(
                onPressed: busy ? null : () => onLimitSource(source),
                child: Text(context.tr('Limit Access')),
              ),
              if (source.state != PeerSourceState.revoked)
                OutlinedButton(
                  onPressed: busy ? null : () => onRevokeSource(source),
                  child: Text(context.tr('Revoke')),
                ),
              TextButton(
                onPressed: busy ? null : () => onForgetSource(source),
                child: Text(
                  context.tr('Forget'),
                  style: const TextStyle(color: AleraTokens.error),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

class const PeerAuditGroup({
  super.key,
  required final bool expanded,
  required final bool loading,
  required final List<PeerAuditRecord> items,
  required final String? error,
  required final VoidCallback onToggle,
  required final VoidCallback onRefresh,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return AleraSettingsGroup(
      title: 'Recent Activity',
      description: 'Metadata only from the past 90 days (up to 200 entries). No prompts, file contents, or paths are recorded.',
      children: <Widget>[
        AleraSettingRow(
          title: 'Recent Activity',
          description: 'Metadata only from the past 90 days (up to 200 entries). No prompts, file contents, or paths are recorded.',
          controlWidth: 340,
          child: Wrap(
            alignment: .end,
            spacing: AleraTokens.space8,
            runSpacing: AleraTokens.space4,
            children: <Widget>[
              if (expanded)
                OutlinedButton(
                  onPressed: loading ? null : onRefresh,
                  child: Text(context.tr('Refresh')),
                ),
              OutlinedButton(
                onPressed: onToggle,
                child: Text(
                  context.tr(
                    expanded ? 'Hide Activity Log' : 'Show Activity Log',
                  ),
                ),
              ),
            ],
          ),
        ),
        if (expanded) ...<Widget>[
          if (loading)
            Padding(
              padding: const EdgeInsets.all(AleraTokens.space16),
              child: Text(
                context.tr('Loading…'),
                style: theme.textTheme.bodySmall?.copyWith(
                  color: AleraTokens.foregroundMuted,
                ),
              ),
            )
          else if (error != null)
            Padding(
              padding: const EdgeInsets.all(AleraTokens.space16),
              child: Text(
                error!,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: AleraTokens.error,
                ),
              ),
            )
          else if (items.isEmpty)
            Padding(
              padding: const EdgeInsets.all(AleraTokens.space16),
              child: Text(
                context.tr('No activity recorded yet.'),
                style: theme.textTheme.bodySmall?.copyWith(
                  color: AleraTokens.foregroundMuted,
                ),
              ),
            )
          else
            for (final record in items)
              Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.space16,
                  vertical: AleraTokens.space12,
                ),
                child: _buildAuditRow(context, theme, record),
              ),
        ],
      ],
    );
  }

  Widget _buildAuditRow(
    BuildContext context,
    ThemeData theme,
    PeerAuditRecord record,
  ) {
    final (outcomeLabel, outcomeColor) = switch (record.outcome) {
      'ok' => ('OK', AleraTokens.success),
      'refused' => ('Refused', AleraTokens.warning),
      'failed' => ('Failed', AleraTokens.error),
      _ => (record.outcome, AleraTokens.foregroundMuted),
    };
    final actor = record.name.isNotEmpty
        ? record.name
        : record.runtimeId.isNotEmpty
        ? record.runtimeId
        : context.tr('Unknown');
    final details = <String>[
      formatPeerTimestamp(context, record.at),
      actor,
      if (record.workId != null && record.workId!.isNotEmpty)
        context.trTemplate('Work ID: {id}', <String, String>{
          'id': record.workId!,
        }),
      if (record.reason != null && record.reason!.isNotEmpty)
        context.trTemplate('Reason: {reason}', <String, String>{
          'reason': record.reason!,
        }),
    ];
    return Row(
      crossAxisAlignment: .center,
      children: <Widget>[
        Expanded(
          child: Column(
            crossAxisAlignment: .start,
            children: <Widget>[
              Text(
                record.action,
                style: AleraTokens.monoStyle.copyWith(
                  color: AleraTokens.foreground,
                ),
              ),
              const SizedBox(height: AleraTokens.space2),
              Text(
                details.join(' · '),
                style: theme.textTheme.bodySmall?.copyWith(
                  color: AleraTokens.foregroundMuted,
                ),
              ),
            ],
          ),
        ),
        const SizedBox(width: AleraTokens.space8),
        AleraBadge(
          label: context.tr(outcomeLabel),
          foregroundColor: outcomeColor,
        ),
      ],
    );
  }
}
