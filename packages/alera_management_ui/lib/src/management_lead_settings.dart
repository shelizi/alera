import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_agent_options.dart';
import 'management_bot_labels.dart';
import 'management_choice_field.dart';
import 'management_lead_models.dart';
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
  bool touch = false,
  Widget Function(String provider, double size)? agentIcon,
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
        touch: touch,
        agentIcon: agentIcon,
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
    this.touch = false,
    this.agentIcon,
    this.onOpenChat,
  });
  final ManagementRoomsController rooms;
  final Locale locale;
  final bool touch;
  final Widget Function(String provider, double size)? agentIcon;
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

  late final _models = ManagementLeadModels(widget.rooms);

  /// Only what was chosen here. The Host remembers the rest.
  String? _model;

  /// Null while they are being read.
  List<String>? _agents;
  bool _saving = false;
  bool _failed = false;

  @override
  void initState() {
    super.initState();
    _loadModels();
    unawaited(_loadAgents());
  }

  @override
  void dispose() {
    _name.dispose();
    _instructions.dispose();
    _models.dispose();
    super.dispose();
  }

  Future<void> _loadAgents() async {
    final agents = await widget.rooms.leadAgents();
    if (!mounted) return;
    final chosen = _provider;
    setState(() {
      _agents = agents;
      _provider ??= const [
        'claude',
        'codex',
      ].where(agents.contains).followedBy(agents).firstOrNull;
    });
    if (_provider != chosen) _loadModels();
  }

  /// Unknown before there is a lead, until the Host answers.
  bool get _choosesModel => _original?.choosesModel ?? true;

  void _loadModels() {
    if (_provider case final provider? when _choosesModel) {
      unawaited(_models.show(provider));
    }
  }

  void _chooseAgent(String id) {
    if (id == _provider) return;
    setState(() {
      _provider = id;
      _model = null;
    });
    _loadModels();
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
      model: _model,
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
            // The Host learns of the chat and its models only later.
            ListenableBuilder(
              listenable: widget.rooms,
              builder: (context, _) => _agentChoice(context),
            ),
            ListenableBuilder(
              listenable: Listenable.merge([widget.rooms, _models]),
              builder: (context, _) => _modelChoice(context),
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

  Widget _agentChoice(BuildContext context) {
    final agents = _agents;
    if (agents == null) return _hint(context, 'Loading…');
    if (agents.isEmpty) {
      return _hint(
        context,
        'No Agent is ready to use. Install and sign in to one first.',
      );
    }
    final provider = _provider;
    return ManagementChoiceField(
      key: const Key('management-lead-agent'),
      name: 'management-lead-agent',
      label: 'Agent',
      shown: managementBotProviderName(provider),
      icon: provider == null ? null : widget.agentIcon?.call(provider, 16),
      value: provider,
      changes: widget.rooms,
      touch: widget.touch,
      choices: () => [
        for (final id in agents)
          (
            value: id,
            name: managementBotProviderName(id),
            detail: [
              managementText(context, managementLeadAgentNote(id)),
              if (widget.rooms.lead?.models[id] case final model?)
                managementText(context, 'Last model: {model}', {
                  'model': model,
                }),
            ].join(' · '),
            icon: widget.agentIcon?.call(id, 16),
          ),
      ],
      onChosen: _saving ? null : _chooseAgent,
    );
  }

  Widget _modelChoice(BuildContext context) {
    if (_provider == null ||
        !_choosesModel ||
        _original == null && !_models.answered) {
      return const SizedBox.shrink();
    }
    final model = _models.model;
    final value = _model ?? model?.value;
    final failed = _models.state == ManagementLeadModelsState.failed;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 4,
      children: [
        ManagementChoiceField(
          key: const Key('management-lead-model'),
          name: 'management-lead-model',
          label: 'Model',
          shown:
              model?.choices
                  .where((choice) => choice.value == value)
                  .firstOrNull
                  ?.name ??
              widget.rooms.lead?.models[_provider] ??
              managementText(context, 'Agent Default'),
          value: value,
          changes: _models,
          touch: widget.touch,
          choices: () => [
            for (final choice
                in _models.model?.choices ?? const <ManagementOptionChoice>[])
              (
                value: choice.value,
                name: choice.name,
                detail: choice.description,
                icon: null,
              ),
          ],
          onChosen: _saving || model == null
              ? null
              : (value) => setState(() => _model = value),
        ),
        if (model == null)
          Row(
            children: [
              Expanded(child: _hint(context, _models.problem)),
              if (failed)
                TextButton(
                  key: const Key('management-lead-model-retry'),
                  onPressed: _saving ? null : _loadModels,
                  child: const ManagementText('Try Again'),
                ),
            ],
          ),
      ],
    );
  }

  Widget _chatLink(BuildContext context) {
    final lead = widget.rooms.lead;
    final chat = lead?.chatId;
    final open = widget.onOpenChat;
    if (chat == null || open == null || lead!.archived)
      return const SizedBox.shrink();
    return Align(
      alignment: AlignmentDirectional.centerStart,
      child: OutlinedButton(
        key: const Key('management-lead-chat'),
        onPressed: () {
          _close();
          open(chat);
        },
        child: const ManagementText('Open Lead Chat'),
      ),
    );
  }
}
