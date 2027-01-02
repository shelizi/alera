import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/badges/alera_badge.dart';
import 'package:alera/src/design_system/forms/alera_setting_row.dart';
import 'package:alera/src/design_system/layout/alera_settings_group.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_row.dart';
import 'package:alera/src/features/peer_access/domain/peer_access_status.dart';
import 'package:alera/src/features/settings/presentation/panes/peer_access_dialogs.dart';
import 'package:alera/src/features/settings/presentation/panes/peer_access_setup.dart';
import 'package:flutter/material.dart';

/// The one line of a folded checklist. What still needs a confirmation is
/// named here, so that closing the list cannot hide it.
class const _PeerChoiceSummary({
  required final Key toggleKey,
  required final int selected,
  required final int total,
  required final bool open,
  required final VoidCallback onToggle,
  final String? title,
  final List<String> attention = const <String>[],
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final count = context.trTemplate(
      'Selected: {selected}/{total}',
      <String, String>{'selected': '$selected', 'total': '$total'},
    );
    return ExternalRow(
      title: title == null ? count : context.tr(title!),
      details: <Widget>[
        if (title != null) ExternalNote(count),
        if (attention.isNotEmpty)
          ExternalNote(
            '${context.tr('Needs Reconfirmation')}: ${attention.join(', ')}',
            color: AleraTokens.error,
          ),
      ],
      controls: <Widget>[
        TextButton(
          key: toggleKey,
          onPressed: onToggle,
          child: Text(context.tr(open ? 'Collapse' : 'Expand')),
        ),
      ],
    );
  }
}

class const PeerAllowedProjects({
  super.key,
  required final List<({String id, String name})> projects,
  required final Set<String> selected,
  required final bool all,
  required final ValueChanged<bool> onAllChanged,
  required final bool busy,
  required final bool open,
  required final VoidCallback onToggle,
  required final ValueChanged<Set<String>> onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: AleraTokens.foregroundMuted,
    );
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        PeerScopeChoice(
          key: const ValueKey('peer-projects-scope'),
          allLabel: 'All Projects',
          selectedLabel: 'Selected Projects Only',
          all: all,
          busy: busy,
          onChanged: onAllChanged,
        ),
        if (all)
          Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space16,
            ),
            child: Text(
              context.tr(
                'All projects are currently open, including those you add later.',
              ),
              style: theme.textTheme.bodyMedium,
            ),
          )
        else if (projects.isEmpty)
          Padding(
            padding: const EdgeInsets.all(AleraTokens.space16),
            child: Text(context.tr('No projects found.'), style: muted),
          )
        else
          _PeerChoiceSummary(
            toggleKey: const ValueKey('peer-projects-toggle'),
            title: 'Allowed Projects',
            selected: projects
                .where((project) => selected.contains(project.id))
                .length,
            total: projects.length,
            open: open,
            onToggle: onToggle,
          ),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space16),
          child: Text(
            context.tr(
              'Choose which projects other computers can dispatch work into. Project limits are not a sandbox.',
            ),
            style: muted,
          ),
        ),
        if (open && !all)
          for (final project in projects)
            Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space16,
                vertical: AleraTokens.space2,
              ),
              child: Row(
                children: <Widget>[
                  Checkbox(
                    value: selected.contains(project.id),
                    onChanged: busy
                        ? null
                        : (checked) {
                            final next = Set<String>.from(selected);
                            if (checked == true) {
                              next.add(project.id);
                            } else {
                              next.remove(project.id);
                            }
                            onChanged(next);
                          },
                  ),
                  const SizedBox(width: AleraTokens.space8),
                  Expanded(
                    child: Text(
                      project.name,
                      style: theme.textTheme.bodyMedium,
                    ),
                  ),
                ],
              ),
            ),
        const SizedBox(height: AleraTokens.space16),
      ],
    );
  }
}

/// Stays below the page while something is not saved.
class const PeerSaveBar({
  super.key,
  required final bool busy,
  required final VoidCallback onDiscard,
  required final VoidCallback onSave,
  final String? error,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Container(
      margin: const EdgeInsets.only(top: AleraTokens.space12),
      padding: const EdgeInsets.all(AleraTokens.space12),
      decoration: BoxDecoration(
        color: AleraTokens.surface,
        borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
        border: Border.all(color: AleraTokens.warning),
      ),
      child: Wrap(
        alignment: .spaceBetween,
        crossAxisAlignment: .center,
        spacing: AleraTokens.space8,
        runSpacing: AleraTokens.space8,
        children: <Widget>[
          Text(
            context.tr('Unsaved changes'),
            style: theme.textTheme.bodyMedium,
          ),
          if (error != null)
            Text(
              error!,
              style: theme.textTheme.bodySmall?.copyWith(
                color: AleraTokens.error,
              ),
            ),
          Wrap(
            spacing: AleraTokens.space8,
            children: <Widget>[
              TextButton(
                onPressed: busy ? null : onDiscard,
                child: Text(context.tr('Discard Changes')),
              ),
              FilledButton(
                onPressed: busy ? null : onSave,
                child: Text(context.tr(busy ? 'Saving…' : 'Save Changes')),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

class const PeerAgentsGroup({
  super.key,
  required final PeerAccessStatus status,
  required final PeerAccessSettings draft,
  required final bool busy,
  required final bool open,
  required final VoidCallback onToggle,
  required final ValueChanged<bool> onAllChanged,
  required final ValueChanged<PeerAccessProfile> onToggleProfile,
  required final ValueChanged<PeerAccessProfile> onReviewProfileRisks,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return AleraSettingsGroup(
      title: 'Allowed Agents',
      description: 'Installed Agents and your own profiles that other computers can run. One that skips permission prompts only runs after you confirm it.',
      children: <Widget>[
        PeerScopeChoice(
          key: const ValueKey('peer-agents-scope'),
          allLabel: 'All Agents',
          selectedLabel: 'Selected Agents Only',
          all: draft.allAgents,
          busy: busy,
          onChanged: onAllChanged,
        ),
        if (status.profiles.isEmpty)
          AleraSettingRow(
            title: 'Allowed Agents',
            description: 'No agent profiles found.',
            child: const SizedBox.shrink(),
          )
        else ...<Widget>[
          _PeerChoiceSummary(
            toggleKey: const ValueKey('peer-agents-toggle'),
            selected: status.profiles.where(draft.allowsProfile).length,
            total: status.profiles.length,
            attention: <String>[
              for (final profile in status.profiles)
                if (draft.choosesProfile(profile.id) &&
                    !draft.allowsProfile(profile))
                  profile.name,
            ],
            open: open,
            onToggle: onToggle,
          ),
          if (open)
            for (final profile in status.profiles)
              _buildProfileRow(context, theme, profile),
        ],
      ],
    );
  }

  Widget _buildProfileRow(
    BuildContext context,
    ThemeData theme,
    PeerAccessProfile profile,
  ) {
    final agreedRisks = draft.profiles[profile.id];
    final selected = draft.choosesProfile(profile.id);
    final consentComplete =
        selected &&
        (agreedRisks == null
            ? !profile.hasRisks
            : isPeerProfileConsentComplete(profile, agreedRisks));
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
            label: context.tr('Needs Reconfirmation'),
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
                onChanged: busy || draft.allAgents
                    ? null
                    : (_) => onToggleProfile(profile),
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
