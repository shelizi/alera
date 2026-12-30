import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/design_system/layout/alera_dialog.dart';
import 'package:alera/src/features/peer_access/domain/peer_access_status.dart';
import 'package:flutter/material.dart';

/// Choice returned when closing access or revoking/forgetting a computer.
enum PeerCloseWorkChoice {
  stop,
  keep,
  askInChat;

  PeerActiveWorkDecision? get toDecision => switch (this) {
    PeerCloseWorkChoice.stop => PeerActiveWorkDecision.stop,
    PeerCloseWorkChoice.keep => PeerActiveWorkDecision.keep,
    PeerCloseWorkChoice.askInChat => null,
  };
}

Future<bool> confirmEnablePeerAccess(BuildContext context) async {
  final agreed = await showDialog<bool>(
    context: context,
    builder: (_) => const AleraConfirmDialog(
      title: 'Enable Access From Other Computers?',
      message: 'Allowing other computers to dispatch work carries real risk. Agents run as the current user on this computer, and project limits are not a sandbox.',
      confirmLabel: 'Enable Access',
      destructive: true,
    ),
  );
  return agreed == true;
}

Future<bool> confirmPeerProfileRisks(
  BuildContext context,
  PeerAccessProfile profile,
) async {
  final agreed = await showDialog<bool>(
    context: context,
    builder: (dialogContext) {
      final theme = Theme.of(dialogContext);
      return AleraDialog(
        maxWidth: 460,
        child: Padding(
          padding: const EdgeInsets.all(AleraTokens.space20),
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .start,
            children: <Widget>[
              Text(
                dialogContext.tr('Confirm Agent Profile Risks'),
                style: theme.textTheme.titleMedium,
              ),
              const SizedBox(height: AleraTokens.space12),
              Text(
                dialogContext.trTemplate(
                  '"{name}" reports the following permissions or risks. Only allow it if you trust approved computers to run it without these safeguards:',
                  <String, String>{'name': profile.name},
                ),
                style: theme.textTheme.bodyMedium?.copyWith(
                  color: AleraTokens.foregroundMuted,
                ),
              ),
              const SizedBox(height: AleraTokens.space12),
              Flexible(
                child: SingleChildScrollView(
                  child: Column(
                    crossAxisAlignment: .start,
                    children: <Widget>[
                      for (final risk in profile.risks)
                        Padding(
                          padding: const EdgeInsets.only(
                            bottom: AleraTokens.space8,
                          ),
                          child: Row(
                            crossAxisAlignment: .start,
                            children: <Widget>[
                              const Text(
                                '- ',
                                style: TextStyle(color: AleraTokens.error),
                              ),
                              Expanded(
                                child: Text(
                                  peerRiskLabel(dialogContext, risk),
                                  style: theme.textTheme.bodySmall,
                                ),
                              ),
                            ],
                          ),
                        ),
                    ],
                  ),
                ),
              ),
              const SizedBox(height: AleraTokens.space20),
              Row(
                children: <Widget>[
                  Expanded(
                    child: TextButton(
                      onPressed: () => Navigator.of(dialogContext).pop(false),
                      child: Text(dialogContext.tr('Cancel')),
                    ),
                  ),
                  const SizedBox(width: AleraTokens.space8),
                  Expanded(
                    child: FilledButton(
                      style: FilledButton.styleFrom(
                        backgroundColor: AleraTokens.error,
                        foregroundColor: AleraTokens.onError,
                      ),
                      onPressed: () => Navigator.of(dialogContext).pop(true),
                      child: Text(dialogContext.tr('I Understand And Allow')),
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

Future<PeerCloseWorkChoice?> choosePeerActiveWorkAction(
  BuildContext context, {
  required String title,
  required String message,
}) {
  return showDialog<PeerCloseWorkChoice>(
    context: context,
    builder: (dialogContext) {
      final theme = Theme.of(dialogContext);
      return AleraDialog(
        maxWidth: 440,
        child: Padding(
          padding: const EdgeInsets.all(AleraTokens.space20),
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: <Widget>[
              Text(title, style: theme.textTheme.titleMedium),
              const SizedBox(height: AleraTokens.space12),
              Text(
                message,
                style: theme.textTheme.bodyMedium?.copyWith(
                  color: AleraTokens.foregroundMuted,
                ),
              ),
              const SizedBox(height: AleraTokens.space20),
              FilledButton(
                style: FilledButton.styleFrom(
                  backgroundColor: AleraTokens.error,
                  foregroundColor: AleraTokens.onError,
                ),
                onPressed: () =>
                    Navigator.of(dialogContext).pop(PeerCloseWorkChoice.stop),
                child: Text(dialogContext.tr('Stop Active Work')),
              ),
              const SizedBox(height: AleraTokens.space8),
              OutlinedButton(
                onPressed: () =>
                    Navigator.of(dialogContext).pop(PeerCloseWorkChoice.keep),
                child: Text(dialogContext.tr('Keep Active Work')),
              ),
              const SizedBox(height: AleraTokens.space8),
              OutlinedButton(
                onPressed: () =>
                    Navigator.of(dialogContext)
                        .pop(PeerCloseWorkChoice.askInChat),
                child: Text(dialogContext.tr('Ask In Group Chat')),
              ),
              const SizedBox(height: AleraTokens.space8),
              TextButton(
                onPressed: () => Navigator.of(dialogContext).pop(null),
                child: Text(dialogContext.tr('Cancel')),
              ),
            ],
          ),
        ),
      );
    },
  );
}

class const PeerSourceLimits({
  required final Set<String>? projectIds,
  required final Set<String>? profileIds,
});

Future<PeerSourceLimits?> editPeerSourceLimitsDialog(
  BuildContext context, {
  required PeerSource source,
  required PeerAccessStatus status,
}) {
  return showDialog<PeerSourceLimits>(
    context: context,
    builder: (dialogContext) =>
        _PeerSourceLimitsDialog(source: source, status: status),
  );
}

class _PeerSourceLimitsDialog extends StatefulWidget {
  const _PeerSourceLimitsDialog({required this.source, required this.status});

  final PeerSource source;
  final PeerAccessStatus status;

  @override
  State<_PeerSourceLimitsDialog> createState() =>
      _PeerSourceLimitsDialogState();
}

class _PeerSourceLimitsDialogState extends State<_PeerSourceLimitsDialog> {
  late bool _allProjects = widget.source.projectIds == null;
  late final Set<String> _selectedProjects = Set<String>.from(
    widget.source.projectIds ?? widget.status.settings.projectIds,
  );
  late bool _allProfiles = widget.source.profileIds == null;
  late final Set<String> _selectedProfiles = Set<String>.from(
    widget.source.profileIds ?? widget.status.settings.profiles.keys,
  );

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final allowedProjects = widget.status.projects
        .where((p) => widget.status.settings.projectIds.contains(p.id))
        .toList(growable: false);
    final allowedProfiles = widget.status.profiles
        .where((p) => widget.status.settings.profiles.containsKey(p.id))
        .toList(growable: false);
    return AleraDialog(
      maxWidth: 460,
      child: Padding(
        padding: const EdgeInsets.all(AleraTokens.space20),
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .start,
          children: <Widget>[
            Text(
              context.trTemplate('Limit Access For {name}', <String, String>{
                'name': widget.source.name,
              }),
              style: theme.textTheme.titleMedium,
            ),
            const SizedBox(height: AleraTokens.space8),
            Text(
              context.tr(
                'Restrict this computer to a subset of the projects and agent profiles allowed above. It can never exceed global limits.',
              ),
              style: theme.textTheme.bodySmall?.copyWith(
                color: AleraTokens.foregroundMuted,
              ),
            ),
            const SizedBox(height: AleraTokens.space12),
            Flexible(
              child: SingleChildScrollView(
                child: Material(
                  type: .transparency,
                  child: Column(
                    crossAxisAlignment: .start,
                    children: <Widget>[
                      CheckboxListTile(
                        dense: true,
                        contentPadding: EdgeInsets.zero,
                        title: Text(context.tr('All Allowed Projects')),
                        value: _allProjects,
                        onChanged: (value) =>
                            setState(() => _allProjects = value ?? true),
                      ),
                      if (!_allProjects)
                        for (final project in allowedProjects)
                          CheckboxListTile(
                            dense: true,
                            contentPadding: const EdgeInsets.only(
                              left: AleraTokens.space16,
                            ),
                            title: Text(project.name),
                            value: _selectedProjects.contains(project.id),
                            onChanged: (checked) {
                              setState(() {
                                if (checked == true) {
                                  _selectedProjects.add(project.id);
                                } else {
                                  _selectedProjects.remove(project.id);
                                }
                              });
                            },
                          ),
                      const SizedBox(height: AleraTokens.space8),
                      CheckboxListTile(
                        dense: true,
                        contentPadding: EdgeInsets.zero,
                        title: Text(context.tr('All Allowed Agents')),
                        value: _allProfiles,
                        onChanged: (value) =>
                            setState(() => _allProfiles = value ?? true),
                      ),
                      if (!_allProfiles)
                        for (final profile in allowedProfiles)
                          CheckboxListTile(
                            dense: true,
                            contentPadding: const EdgeInsets.only(
                              left: AleraTokens.space16,
                            ),
                            title: Text(profile.name),
                            value: _selectedProfiles.contains(profile.id),
                            onChanged: (checked) {
                              setState(() {
                                if (checked == true) {
                                  _selectedProfiles.add(profile.id);
                                } else {
                                  _selectedProfiles.remove(profile.id);
                                }
                              });
                            },
                          ),
                    ],
                  ),
                ),
              ),
            ),
            const SizedBox(height: AleraTokens.space16),
            Row(
              children: <Widget>[
                Expanded(
                  child: TextButton(
                    onPressed: () => Navigator.of(context).pop(null),
                    child: Text(context.tr('Cancel')),
                  ),
                ),
                const SizedBox(width: AleraTokens.space8),
                Expanded(
                  child: FilledButton(
                    onPressed: () => Navigator.of(context).pop(
                      PeerSourceLimits(
                        projectIds: _allProjects ? null : _selectedProjects,
                        profileIds: _allProfiles ? null : _selectedProfiles,
                      ),
                    ),
                    child: Text(context.tr('Save')),
                  ),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

String peerRiskLabel(BuildContext context, String marker) {
  final key = peerRiskDescriptionKey(marker);
  if (key == null) {
    return marker;
  }
  return '${context.tr(key)} ($marker)';
}
