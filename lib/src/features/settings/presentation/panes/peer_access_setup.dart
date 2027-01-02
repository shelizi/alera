import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/layout/alera_dialog.dart';
import 'package:alera/src/features/peer_access/domain/peer_access_status.dart';
import 'package:alera/src/features/settings/presentation/panes/peer_access_dialogs.dart';
import 'package:flutter/material.dart';

/// All of them, also those added later, or only the chosen ones.
class const PeerScopeChoice({
  super.key,
  required final String allLabel,
  required final String selectedLabel,
  required final bool all,
  required final bool busy,
  required final ValueChanged<bool> onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(
      horizontal: AleraTokens.space16,
      vertical: AleraTokens.space8,
    ),
    child: Align(
      alignment: .centerLeft,
      child: SegmentedButton<bool>(
        showSelectedIcon: false,
        segments: <ButtonSegment<bool>>[
          ButtonSegment<bool>(value: true, label: Text(context.tr(allLabel))),
          ButtonSegment<bool>(
            value: false,
            label: Text(context.tr(selectedLabel)),
          ),
        ],
        selected: <bool>{all},
        onSelectionChanged: busy ? null : (values) => onChanged(values.single),
      ),
    ),
  );
}

/// What the user of this computer agreed to when turning access on.
class const PeerEnableChoice({
  required final bool limitProjects,
  required final bool limitAgents,
});

/// One confirmation for turning access on: every Agent that can act without
/// asking is listed here, and agreeing covers all of them. [accessAlreadyOn]
/// asks only about the Agents.
Future<PeerEnableChoice?> confirmPeerAccessRisks(
  BuildContext context, {
  required PeerAccessSettings settings,
  required List<PeerAccessProfile> risky,
  bool accessAlreadyOn = false,
}) {
  return showDialog<PeerEnableChoice>(
    context: context,
    builder: (dialog) {
      final theme = Theme.of(dialog);
      final muted = theme.textTheme.bodyMedium?.copyWith(
        color: AleraTokens.foregroundMuted,
      );
      Widget limit(String text, String action, PeerEnableChoice choice) => Wrap(
        spacing: AleraTokens.space8,
        crossAxisAlignment: .center,
        children: <Widget>[
          Text(dialog.tr(text), style: theme.textTheme.bodyMedium),
          TextButton(
            onPressed: () => Navigator.of(dialog).pop(choice),
            child: Text(dialog.tr(action)),
          ),
        ],
      );
      return AleraDialog(
        maxWidth: 480,
        child: Padding(
          padding: const EdgeInsets.all(AleraTokens.space20),
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .start,
            children: <Widget>[
              Text(
                dialog.tr(
                  accessAlreadyOn
                      ? 'Allow Agents That Act Without Asking?'
                      : 'Enable Access From Other Computers?',
                ),
                style: theme.textTheme.titleMedium,
              ),
              const SizedBox(height: AleraTokens.space12),
              Flexible(
                child: SingleChildScrollView(
                  child: Column(
                    crossAxisAlignment: .start,
                    children: <Widget>[
                      Text(
                        dialog.tr(
                          'Allowing other computers to dispatch work carries real risk. Agents run as the current user on this computer, and project limits are not a sandbox.',
                        ),
                        style: muted,
                      ),
                      if (!accessAlreadyOn && settings.allProjects)
                        limit(
                          'All projects are currently open.',
                          'Open Selected Projects Only',
                          const PeerEnableChoice(
                            limitProjects: true,
                            limitAgents: false,
                          ),
                        ),
                      if (!accessAlreadyOn && settings.allAgents)
                        limit(
                          'All Agents are currently allowed.',
                          'Allow Selected Agents Only',
                          const PeerEnableChoice(
                            limitProjects: false,
                            limitAgents: true,
                          ),
                        ),
                      if (risky.isNotEmpty) ...<Widget>[
                        const SizedBox(height: AleraTokens.space8),
                        Text(
                          dialog.tr(
                            'These Agents act without asking for permission. Approved computers can run them on this computer without these safeguards:',
                          ),
                          style: theme.textTheme.bodyMedium?.copyWith(
                            color: AleraTokens.warning,
                          ),
                        ),
                        for (final profile in risky) ...<Widget>[
                          const SizedBox(height: AleraTokens.space8),
                          Text(profile.name, style: theme.textTheme.bodyMedium),
                          for (final risk in profile.risks)
                            Text(
                              '- ${peerRiskLabel(dialog, risk)}',
                              style: theme.textTheme.bodySmall,
                            ),
                        ],
                      ],
                    ],
                  ),
                ),
              ),
              const SizedBox(height: AleraTokens.space20),
              Row(
                children: <Widget>[
                  Expanded(
                    child: TextButton(
                      onPressed: () => Navigator.of(dialog).pop(),
                      child: Text(dialog.tr('Cancel')),
                    ),
                  ),
                  const SizedBox(width: AleraTokens.space8),
                  Expanded(
                    child: FilledButton(
                      style: FilledButton.styleFrom(
                        backgroundColor: AleraTokens.error,
                        foregroundColor: AleraTokens.onError,
                      ),
                      onPressed: () => Navigator.of(dialog).pop(
                        const PeerEnableChoice(
                          limitProjects: false,
                          limitAgents: false,
                        ),
                      ),
                      child: Text(
                        dialog.tr(
                          accessAlreadyOn
                              ? 'I Understand And Allow'
                              : 'Enable Access',
                        ),
                      ),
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
}

/// What is still missing before another computer can give this one work.
List<String> peerMissingSetup(PeerAccessStatus status) {
  final settings = status.settings;
  return <String>[
    if (!settings.enabled) 'Accepting work from other computers is off.',
    if (!status.projects.any((project) => settings.offersProject(project.id)))
      'No project is open to other computers.',
    if (!status.profiles.any(settings.allowsProfile))
      'No Agent is allowed for other computers.',
  ];
}

/// Shown once a computer was approved. It says what is open, lists what is
/// missing and lets the user check it there. Returns the new settings, or null
/// when nothing is to be changed.
Future<PeerAccessSettings?> showPeerPairedDialog(
  BuildContext context, {
  required String name,
  required PeerAccessStatus status,
}) {
  final current = status.settings;
  final missingProjects = !status.projects.any(
    (project) => current.offersProject(project.id),
  );
  final missingAgents = !status.profiles.any(current.allowsProfile);
  var next = current;
  return showDialog<PeerAccessSettings>(
    context: context,
    builder: (dialog) => StatefulBuilder(
      builder: (dialog, setState) {
        final theme = Theme.of(dialog);
        final missing = peerMissingSetup(status);
        return AleraDialog(
          maxWidth: 480,
          child: Padding(
            padding: const EdgeInsets.all(AleraTokens.space20),
            child: Column(
              mainAxisSize: .min,
              crossAxisAlignment: .start,
              children: <Widget>[
                Text(
                  dialog.trTemplate('Paired With {name}', <String, String>{
                    'name': name,
                  }),
                  style: theme.textTheme.titleMedium,
                ),
                const SizedBox(height: AleraTokens.space12),
                Flexible(
                  child: SingleChildScrollView(
                    child: Material(
                      type: .transparency,
                      child: Column(
                        crossAxisAlignment: .start,
                        children: <Widget>[
                          if (current.allProjects)
                            Text(dialog.tr('All projects are currently open.')),
                          if (current.allAgents)
                            Text(
                              dialog.tr('All Agents are currently allowed.'),
                            ),
                          if (missing.isEmpty)
                            Text(
                              dialog.tr(
                                'Nothing else is needed. You can change this at any time in these settings.',
                              ),
                            ),
                          for (final line in missing)
                            Text(
                              dialog.tr(line),
                              style: theme.textTheme.bodyMedium?.copyWith(
                                color: AleraTokens.warning,
                              ),
                            ),
                          if (missingProjects)
                            for (final project in status.projects)
                              CheckboxListTile(
                                dense: true,
                                contentPadding: EdgeInsets.zero,
                                title: Text(project.name),
                                value: next.projectIds.contains(project.id),
                                onChanged: (checked) => setState(() {
                                  final ids = <String>{...next.projectIds};
                                  checked == true
                                      ? ids.add(project.id)
                                      : ids.remove(project.id);
                                  next = next.copyWith(projectIds: ids);
                                }),
                              ),
                          if (missingAgents)
                            for (final profile in status.profiles)
                              CheckboxListTile(
                                dense: true,
                                contentPadding: EdgeInsets.zero,
                                title: Text(profile.name),
                                // Checking is the consent, so the risks are
                                // shown beside the box.
                                subtitle: profile.hasRisks
                                    ? Text(
                                        <String>[
                                          for (final risk in profile.risks)
                                            peerRiskLabel(dialog, risk),
                                        ].join('\n'),
                                        style: theme.textTheme.bodySmall
                                            ?.copyWith(
                                              color: AleraTokens.warning,
                                            ),
                                      )
                                    : null,
                                value: next.allowsProfile(profile),
                                onChanged: (checked) => setState(() {
                                  final agreed = <String, Set<String>>{
                                    ...next.profiles,
                                  };
                                  checked == true
                                      ? agreed[profile.id] = profile.risks
                                            .toSet()
                                      : agreed.remove(profile.id);
                                  next = next.copyWith(profiles: agreed);
                                }),
                              ),
                        ],
                      ),
                    ),
                  ),
                ),
                const SizedBox(height: AleraTokens.space16),
                Row(
                  mainAxisAlignment: .end,
                  children: <Widget>[
                    TextButton(
                      onPressed: () => Navigator.of(dialog).pop(),
                      child: Text(dialog.tr('Close')),
                    ),
                    if (missingProjects || missingAgents) ...<Widget>[
                      const SizedBox(width: AleraTokens.space8),
                      FilledButton(
                        onPressed: next == current
                            ? null
                            : () => Navigator.of(dialog).pop(next),
                        child: Text(dialog.tr('Save')),
                      ),
                    ],
                  ],
                ),
              ],
            ),
          ),
        );
      },
    ),
  );
}

/// The name other computers, phones and browsers see.
class const PeerComputerName({
  super.key,
  required final String? customName,
  required final String systemName,
  required final bool busy,
  required final ValueChanged<String> onSave,
}) extends StatefulWidget {
  @override
  State<PeerComputerName> createState() => _PeerComputerNameState();
}

class _PeerComputerNameState extends State<PeerComputerName> {
  late final TextEditingController _controller = TextEditingController(
    text: widget.customName ?? '',
  );

  @override
  void didUpdateWidget(PeerComputerName old) {
    super.didUpdateWidget(old);
    if (old.customName != widget.customName) {
      _controller.text = widget.customName ?? '';
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.all(AleraTokens.space16),
    child: Row(
      children: <Widget>[
        Expanded(
          child: TextField(
            key: const ValueKey('peer-computer-name'),
            controller: _controller,
            enabled: !widget.busy,
            maxLength: 64,
            onSubmitted: (value) => widget.onSave(value.trim()),
            decoration: InputDecoration(
              labelText: context.tr('Computer Name'),
              hintText: widget.systemName,
              helperText: context.tr(
                'Leave it empty to use the name of the system.',
              ),
              counterText: '',
            ),
          ),
        ),
        const SizedBox(width: AleraTokens.space8),
        OutlinedButton(
          onPressed: widget.busy
              ? null
              : () => widget.onSave(_controller.text.trim()),
          child: Text(context.tr('Save Name')),
        ),
      ],
    ),
  );
}
