import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_bot_labels.dart';
import 'management_localizations.dart';
import 'management_rooms_controller.dart';

const _defaultInstructions =
    'Answer short questions yourself. For work on a project, make a short plan first, hand each part to the Agent that suits it, check what comes back and report the result briefly.';

/// The Host counts UTF-16 units and refuses more.
const _maxName = 80;
const _maxInstructions = 500;

/// Sets up the lead of the group chat, or changes it.
Future<void> showManagementLeadSettings(
  BuildContext context, {
  required ManagementRoomsController rooms,
  ValueChanged<String>? onOpenChat,
}) {
  // A route is outside of the locale around the group chat.
  final locale = managementLocale(context);
  return showDialog<void>(
    context: context,
    // What was typed must not be lost to a click beside it.
    barrierDismissible: false,
    builder: (_) => ManagementLocaleScope(
      locale: locale,
      child: ManagementLeadSettings(
        rooms: rooms,
        locale: locale,
        onOpenChat: onOpenChat,
      ),
    ),
  );
}

class ManagementLeadSettings extends StatefulWidget {
  const ManagementLeadSettings({
    super.key,
    required this.rooms,
    required this.locale,
    this.onOpenChat,
  });
  final ManagementRoomsController rooms;
  final Locale locale;
  final ValueChanged<String>? onOpenChat;

  @override
  State<ManagementLeadSettings> createState() => _ManagementLeadSettingsState();
}

class _ManagementLeadSettingsState extends State<ManagementLeadSettings> {
  /// Read once, so a refresh never replaces what is being entered.
  late final ManagementRoomLead? _original = widget.rooms.lead;
  late final _name = TextEditingController(
    text: _original?.name ?? managementTranslate(widget.locale, 'Lead'),
  );
  late final _instructions = TextEditingController(
    text:
        _original?.instructions ??
        managementTranslate(widget.locale, _defaultInstructions),
  );
  late String? _provider = _original?.provider;
  late bool _asksFirst = _original?.asksFirst ?? false;

  /// Null while they are being read.
  List<String>? _agents;
  bool _saving = false;
  bool _failed = false;

  @override
  void initState() {
    super.initState();
    unawaited(_loadAgents());
  }

  @override
  void dispose() {
    _name.dispose();
    _instructions.dispose();
    super.dispose();
  }

  Future<void> _loadAgents() async {
    var agents = const <String>[];
    try {
      agents = await widget.rooms.availableAgents();
    } catch (_) {
      // Shown as none, which says what to check.
    }
    if (!mounted) return;
    setState(() {
      // The current Agent stays a choice, so the rest can still be changed.
      final current = _original?.provider;
      _agents = [
        ...agents,
        if (current != null && !agents.contains(current)) current,
      ];
      _provider ??= const [
        'claude',
        'codex',
      ].where(agents.contains).followedBy(agents).firstOrNull;
    });
  }

  bool get _valid {
    final name = _name.text.trim();
    return name.isNotEmpty &&
        name.length <= _maxName &&
        _instructions.text.trim().length <= _maxInstructions &&
        _provider != null;
  }

  void _close() {
    // Saving may end while the dialog is already on its way out.
    if (ModalRoute.of(context)?.isCurrent ?? false) Navigator.pop(context);
  }

  Future<void> _save() async {
    setState(() {
      _saving = true;
      _failed = false;
    });
    final saved = await widget.rooms.saveLead(
      name: _name.text.trim(),
      instructions: _instructions.text.trim(),
      provider: _provider!,
      asksFirst: _asksFirst,
    );
    if (!mounted) return;
    if (saved) return _close();
    setState(() {
      _saving = false;
      _failed = true;
    });
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return AlertDialog(
      scrollable: true,
      insetPadding: const EdgeInsets.all(16),
      title: const ManagementText('Lead Settings'),
      content: SizedBox(
        width: 460,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: 12,
          children: [
            _hint(
              context,
              'The lead gets every message that names nobody. You can still write to others with @.',
            ),
            TextField(
              key: const Key('management-lead-name'),
              controller: _name,
              enabled: !_saving,
              maxLength: _maxName,
              decoration: InputDecoration(
                labelText: managementText(context, 'Name'),
                counterText: '',
              ),
              onChanged: (_) => setState(() {}),
            ),
            TextField(
              key: const Key('management-lead-instructions'),
              controller: _instructions,
              enabled: !_saving,
              maxLength: _maxInstructions,
              minLines: 3,
              maxLines: 6,
              decoration: InputDecoration(
                labelText: managementText(context, 'Instructions'),
                alignLabelWithHint: true,
              ),
              onChanged: (_) => setState(() {}),
            ),
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: TextButton(
                onPressed: _saving
                    ? null
                    : () => setState(
                        () => _instructions.text = managementText(
                          context,
                          _defaultInstructions,
                        ),
                      ),
                child: const ManagementText('Restore Default'),
              ),
            ),
            ManagementText('Agent', style: theme.textTheme.titleSmall),
            // The Host learns of the chat and its models only later.
            ListenableBuilder(
              listenable: widget.rooms,
              builder: (context, _) => _agentChoices(context),
            ),
            if (_original != null)
              _hint(
                context,
                'Changing the Agent keeps the instructions, memory, conversation and running work. The model you last used with it comes back too.',
              ),
            SwitchListTile(
              key: const Key('management-lead-asks'),
              contentPadding: EdgeInsets.zero,
              title: const ManagementText('Ask Before Starting Workers'),
              subtitle: const ManagementText(
                'The lead asks in the group chat and waits for your answer. This is an instruction to it, not a lock.',
              ),
              value: _asksFirst,
              onChanged: _saving
                  ? null
                  : (value) => setState(() => _asksFirst = value),
            ),
            ListenableBuilder(
              listenable: widget.rooms,
              builder: (context, _) => _chatLink(context),
            ),
            if (_failed)
              ManagementText(
                'The lead could not be changed. Wait until it has answered, then try again.',
                style: TextStyle(color: theme.colorScheme.error),
              ),
          ],
        ),
      ),
      actions: [
        TextButton(onPressed: _close, child: const ManagementText('Cancel')),
        FilledButton(
          key: const Key('management-lead-save'),
          onPressed: _valid && !_saving ? () => unawaited(_save()) : null,
          child: const ManagementText('Save'),
        ),
      ],
    );
  }

  Widget _hint(BuildContext context, String text) {
    final theme = Theme.of(context);
    return ManagementText(
      text,
      style: theme.textTheme.bodySmall?.copyWith(
        color: theme.colorScheme.onSurfaceVariant,
      ),
    );
  }

  Widget _agentChoices(BuildContext context) {
    final agents = _agents;
    if (agents == null) return _hint(context, 'Loading…');
    if (agents.isEmpty) {
      return _hint(
        context,
        'No Agent is ready to use. Install and sign in to one first.',
      );
    }
    final models = widget.rooms.lead?.models ?? const {};
    return RadioGroup<String>(
      groupValue: _provider,
      onChanged: (id) {
        if (!_saving) setState(() => _provider = id);
      },
      child: Column(
        children: [
          for (final id in agents)
            RadioListTile<String>(
              key: ValueKey('management-lead-agent-$id'),
              value: id,
              enabled: !_saving,
              contentPadding: EdgeInsets.zero,
              dense: true,
              title: Text(managementBotProviderName(id)),
              subtitle: Text(
                [
                  managementText(
                    context,
                    id == 'claude' || id == 'codex'
                        ? 'Recommended'
                        : 'Not Fully Tested',
                  ),
                  if (models[id] case final model?)
                    managementText(context, 'Last model: {model}', {
                      'model': model,
                    }),
                ].join(' · '),
              ),
            ),
        ],
      ),
    );
  }

  Widget _chatLink(BuildContext context) {
    final lead = widget.rooms.lead;
    final chat = lead?.chatId;
    final open = widget.onOpenChat;
    if (chat == null || open == null || lead!.archived)
      return const SizedBox.shrink();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        OutlinedButton(
          key: const Key('management-lead-chat'),
          onPressed: () {
            _close();
            open(chat);
          },
          child: const ManagementText('Open Lead Chat'),
        ),
        const SizedBox(height: 4),
        _hint(context, 'Choose its model in its own chat.'),
      ],
    );
  }
}
