import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/layout/alera_settings_group.dart';
import 'package:alera/src/features/external_agents/application/external_agents_controller.dart';
import 'package:alera/src/features/external_agents/domain/external_access.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_dialogs.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_row.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_words.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

/// Hidden file names and recent calls, closed until asked for.
class const ExternalAdvancedGroup({
  super.key,
  required final ExternalAgentsController controller,
}) extends StatefulWidget {
  @override
  State<ExternalAdvancedGroup> createState() => _ExternalAdvancedGroupState();
}

class _ExternalAdvancedGroupState extends State<ExternalAdvancedGroup> {
  late final TextEditingController _globs;
  late List<String> _saved;
  bool _open = false;

  @override
  void initState() {
    super.initState();
    _saved = widget.controller.access?.denyGlobs ?? const <String>[];
    _globs = TextEditingController(text: _saved.join('\n'));
  }

  @override
  void didUpdateWidget(ExternalAdvancedGroup oldWidget) {
    super.didUpdateWidget(oldWidget);
    final latest = widget.controller.access?.denyGlobs ?? const <String>[];
    // Keeps what the user is typing unless the stored list changed.
    if (!listEquals(latest, _saved)) {
      _saved = latest;
      _globs.text = latest.join('\n');
    }
  }

  @override
  void dispose() {
    _globs.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final next = <String>[
      for (final line in _globs.text.split('\n'))
        if (line.trim().isNotEmpty) line.trim(),
    ];
    if (_saved.any((glob) => !next.contains(glob))) {
      final agreed = await confirmExternalChange(
        context,
        title: 'Show These Files Again?',
        message: context.tr(
          'Some names are no longer hidden, so external Agents will be able to read matching files in shared projects.',
        ),
        confirmLabel: 'Save',
        destructive: true,
      );
      if (!agreed || !mounted) return;
    }
    await widget.controller.setDenyGlobs(next);
  }

  void _toggle() {
    setState(() => _open = !_open);
    if (_open) widget.controller.loadAudit();
  }

  @override
  Widget build(BuildContext context) {
    final controller = widget.controller;
    return AleraSettingsGroup(
      title: 'Advanced',
      children: <Widget>[
        ExternalRow(
          title: context.tr('Hidden Files And Recent Calls'),
          controls: <Widget>[
            TextButton(
              key: const ValueKey('external-advanced-toggle'),
              onPressed: _toggle,
              child: Text(context.tr(_open ? 'Hide' : 'Show')),
            ),
          ],
        ),
        if (_open) ...<Widget>[
          Padding(
            padding: const EdgeInsets.all(AleraTokens.space16),
            child: Column(
              crossAxisAlignment: .start,
              children: <Widget>[
                Text(context.tr('More Hidden File Names')),
                const SizedBox(height: AleraTokens.space4),
                ExternalNote(
                  context.tr(
                    'One pattern per line, such as *.local. Keys, credentials and ignored files are always hidden.',
                  ),
                ),
                const SizedBox(height: AleraTokens.space8),
                TextField(
                  key: const ValueKey('external-deny-globs'),
                  controller: _globs,
                  minLines: 2,
                  maxLines: 8,
                ),
                const SizedBox(height: AleraTokens.space8),
                OutlinedButton(
                  onPressed: controller.busy ? null : _save,
                  child: Text(context.tr('Save File Names')),
                ),
              ],
            ),
          ),
          ExternalRow(
            title: context.tr('Recent Calls'),
            details: <Widget>[
              if (controller.auditError case final failure?)
                ExternalNote(failure.toString(), color: AleraTokens.error)
              else if (controller.auditLoaded && controller.audit.isEmpty)
                ExternalNote(context.tr('No calls yet.')),
              for (final record in controller.audit) _record(context, record),
            ],
            controls: <Widget>[
              TextButton(
                onPressed: controller.loadAudit,
                child: Text(context.tr('Refresh')),
              ),
              if (controller.auditHasMore)
                TextButton(
                  onPressed: () => controller.loadAudit(more: true),
                  child: Text(context.tr('Load More')),
                ),
            ],
          ),
        ],
      ],
    );
  }

  Widget _record(BuildContext context, ExternalAuditRecord record) {
    final agent = widget.controller.access?.agents
        .where((agent) => agent.agentId == record.agentId)
        .firstOrNull;
    final ok = record.code.isEmpty || record.code == 'ok';
    return ExternalNote(
      <String>[
        externalTime(context, record.at),
        agent?.displayName ?? context.tr('Unknown Agent'),
        context.tr(externalToolName(record.tool)),
        ?record.path,
        if (!ok)
          context.trTemplate('Refused ({code})', <String, String>{
            'code': record.code,
          }),
      ].join(' · '),
      color: ok ? null : AleraTokens.warning,
    );
  }
}
