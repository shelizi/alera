import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/design_system/layout/alera_dialog.dart';
import 'package:alera/src/features/external_agents/domain/external_access.dart';
import 'package:flutter/material.dart';

const String externalPasswordWarning =
    'Passwords written in the code will be seen too.';

const String externalCommandWarning =
    'A command runs as you: it can read, change and delete anything you can, also outside the project, and use the network. Alera cannot confine it.';

/// [message] is already translated.
Future<bool> confirmExternalChange(
  BuildContext context, {
  required String title,
  required String message,
  required String confirmLabel,
  bool destructive = false,
}) async {
  final agreed = await showDialog<bool>(
    context: context,
    builder: (_) => AleraConfirmDialog(
      title: title,
      message: message,
      confirmLabel: confirmLabel,
      destructive: destructive,
    ),
  );
  return agreed == true;
}

typedef ExternalGrantChoice = ({
  String? agentId,
  String? displayName,
  bool canWrite,
});

Future<ExternalGrantChoice?> chooseExternalGrant(
  BuildContext context, {
  required ExternalPendingGrant grant,
  required List<ExternalAgentRecord> agents,
}) => showDialog<ExternalGrantChoice>(
  context: context,
  builder: (_) => _GrantDialog(grant: grant, agents: agents),
);

class const _GrantDialog({
  required final ExternalPendingGrant grant,
  required final List<ExternalAgentRecord> agents,
}) extends StatefulWidget {
  @override
  State<_GrantDialog> createState() => _GrantDialogState();
}

class _GrantDialogState extends State<_GrantDialog> {
  late final TextEditingController _name;

  /// Empty for a new external Agent.
  String _agentId = '';
  bool _canWrite = false;

  @override
  void initState() {
    super.initState();
    final clientName = widget.grant.clientName.trim();
    _name = TextEditingController(
      text: clientName.length > 40 ? clientName.substring(0, 40) : clientName,
    );
  }

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  /// An existing Agent keeps what it may do, or it would become read only.
  void _choose(String agentId) => setState(() {
    _agentId = agentId;
    _canWrite = widget.agents.any(
      (agent) => agent.agentId == agentId && agent.canWrite,
    );
  });

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: AleraTokens.foregroundMuted,
    );
    final ready = _agentId.isNotEmpty || _name.text.trim().isNotEmpty;
    return AleraDialog(
      maxWidth: 460,
      child: Padding(
        padding: const EdgeInsets.all(AleraTokens.space20),
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: <Widget>[
              Text(
                context.tr('Confirm Connection'),
                style: theme.textTheme.titleMedium,
              ),
              const SizedBox(height: AleraTokens.space12),
              Text(
                context.trTemplate(
                  '"{name}" will be able to read the projects you shared. Only confirm a connection you started yourself.',
                  <String, String>{'name': widget.grant.clientName},
                ),
                style: muted,
              ),
              const SizedBox(height: AleraTokens.space12),
              AleraDropdownField<String>(
                key: const ValueKey('external-grant-agent'),
                labelText: context.tr('Connect As'),
                value: _agentId,
                entries: <AleraDropdownFieldEntry<String>>[
                  const AleraDropdownFieldEntry<String>(
                    value: '',
                    label: 'New External Agent',
                  ),
                  for (final agent in widget.agents)
                    AleraDropdownFieldEntry<String>(
                      value: agent.agentId,
                      label: agent.displayName,
                      localizeLabel: false,
                    ),
                ],
                onChanged: _choose,
              ),
              const SizedBox(height: AleraTokens.space12),
              if (_agentId.isEmpty)
                TextField(
                  key: const ValueKey('external-grant-name'),
                  controller: _name,
                  maxLength: 40,
                  decoration: InputDecoration(labelText: context.tr('Name')),
                  onChanged: (_) => setState(() {}),
                )
              else
                Text(
                  context.tr(
                    'Its earlier connection stops working right away. Work and messages are kept.',
                  ),
                  style: muted,
                ),
              const SizedBox(height: AleraTokens.space12),
              AleraDropdownField<bool>(
                key: const ValueKey('external-grant-access'),
                labelText: context.tr('Permission'),
                value: _canWrite,
                entries: const <AleraDropdownFieldEntry<bool>>[
                  AleraDropdownFieldEntry<bool>(
                    value: false,
                    label: 'Read Only',
                  ),
                  AleraDropdownFieldEntry<bool>(
                    value: true,
                    label: 'Read And Write',
                  ),
                ],
                onChanged: (value) => setState(() => _canWrite = value),
              ),
              if (_canWrite) ...<Widget>[
                const SizedBox(height: AleraTokens.space8),
                Text(
                  context.tr(externalPasswordWarning),
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: AleraTokens.warning,
                  ),
                ),
                Text(
                  context.tr(
                    'Running commands stays off until you also allow it for this Agent and for a project.',
                  ),
                  style: muted,
                ),
              ],
              const SizedBox(height: AleraTokens.space20),
              Wrap(
                alignment: .end,
                spacing: AleraTokens.space8,
                runSpacing: AleraTokens.space8,
                children: <Widget>[
                  TextButton(
                    onPressed: () => Navigator.of(context).pop(),
                    child: Text(context.tr('Cancel')),
                  ),
                  FilledButton(
                    onPressed: ready
                        ? () => Navigator.of(context).pop((
                            agentId: _agentId.isEmpty ? null : _agentId,
                            displayName: _agentId.isEmpty
                                ? _name.text.trim()
                                : null,
                            canWrite: _canWrite,
                          ))
                        : null,
                    child: Text(context.tr('Confirm Connection')),
                  ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}
