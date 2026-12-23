import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera/src/design_system/layout/alera_dialog.dart';
import 'package:alera/src/design_system/layout/alera_dialog_header.dart';
import 'package:alera/src/features/management_agent/application/management_bots_controller.dart';
import 'package:alera/src/features/management_agent/application/management_bots_store.dart';
import 'package:alera/src/features/management_agent/presentation/management_bot_avatar.dart';
import 'package:alera/src/features/management_agent/presentation/management_bot_templates.dart';
import 'package:flutter/material.dart';

String managementBotProviderName(String? id) => switch (id) {
  'claude' => 'Claude Code',
  'codex' => 'Codex',
  'agy' => 'Antigravity',
  'devin' => 'Devin',
  'grok' => 'Grok',
  'pi' => 'Pi Agent',
  _ => id ?? '',
};

/// Creates or edits a Bot. Nothing is created until the primary action.
class ManagementBotEditorDialog extends StatefulWidget {
  const ManagementBotEditorDialog({
    super.key,
    this.original,
    this.browseTemplates = false,
    required this.loadProviders,
  });

  final ManagementBot? original;
  final bool browseTemplates;
  final Future<List<String>> Function() loadProviders;

  @override
  State<ManagementBotEditorDialog> createState() =>
      _ManagementBotEditorDialogState();
}

class _ManagementBotEditorDialogState extends State<ManagementBotEditorDialog> {
  late final _name = TextEditingController(text: widget.original?.name ?? '');
  late final _purpose = TextEditingController(
    text: widget.original?.purpose ?? '',
  );
  late String _avatar = widget.original?.avatar ?? 'bot';
  late String? _provider = widget.original?.provider;
  late bool _templates = widget.browseTemplates;
  List<String>? _providers;
  bool _providersFailed = false;

  @override
  void initState() {
    super.initState();
    unawaited(_loadProviders());
  }

  Future<void> _loadProviders() async {
    try {
      final rows = await widget.loadProviders();
      if (!mounted) return;
      setState(() {
        _providers = rows;
        _provider ??= rows.firstOrNull;
      });
    } catch (_) {
      if (mounted) setState(() => _providersFailed = true);
    }
  }

  @override
  void dispose() {
    _name.dispose();
    _purpose.dispose();
    super.dispose();
  }

  void _submit() {
    if (_name.text.trim().isEmpty) return;
    Navigator.pop<ManagementBotDraft>(context, (
      name: _name.text,
      purpose: _purpose.text,
      avatar: _avatar,
      provider: _provider,
    ));
  }

  void _use(ManagementBotTemplate template) => setState(() {
    _name.text = context.tr(template.name);
    _purpose.text = context.tr(template.purpose);
    _avatar = template.avatar;
    _templates = false;
  });

  @override
  Widget build(BuildContext context) => AleraDialog(
    maxWidth: AleraTokens.dialogWideWidth,
    child: Padding(
      padding: const EdgeInsets.all(AleraTokens.space20),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AleraDialogHeader(
            title: _templates
                ? 'Browse Templates'
                : widget.original == null
                ? 'New Bot'
                : 'Edit Bot',
            onClose: () => Navigator.pop(context),
          ),
          const SizedBox(height: AleraTokens.space12),
          Flexible(
            child: SingleChildScrollView(
              child: _templates ? _templateList() : _form(),
            ),
          ),
          const SizedBox(height: AleraTokens.space16),
          if (_templates)
            Align(
              alignment: Alignment.centerRight,
              child: TextButton(
                onPressed: () => setState(() => _templates = false),
                child: Text(context.tr('Start From Scratch')),
              ),
            )
          else
            Row(
              mainAxisAlignment: MainAxisAlignment.end,
              children: [
                TextButton(
                  onPressed: () => Navigator.pop(context),
                  child: Text(context.tr('Cancel')),
                ),
                const SizedBox(width: AleraTokens.space8),
                FilledButton(
                  key: const Key('management-bot-save'),
                  onPressed: _name.text.trim().isEmpty ? null : _submit,
                  child: Text(
                    context.tr(
                      widget.original == null ? 'Create Bot' : 'Save Bot',
                    ),
                  ),
                ),
              ],
            ),
        ],
      ),
    ),
  );

  Widget _templateList() => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      for (final template in managementBotTemplates)
        ListTile(
          key: ValueKey('management-bot-template-${template.avatar}'),
          contentPadding: const EdgeInsets.symmetric(
            horizontal: AleraTokens.space8,
          ),
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(AleraTokens.radiusLg),
          ),
          leading: ManagementBotAvatar(
            picture: template.avatar,
            size: AleraTokens.space32,
          ),
          title: Text(context.tr(template.name)),
          subtitle: Text(
            context.tr(template.purpose),
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
          ),
          onTap: () => _use(template),
        ),
    ],
  );

  Widget _form() => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          ManagementBotAvatar(picture: _avatar, size: AleraTokens.space48),
          const SizedBox(width: AleraTokens.space12),
          Expanded(
            child: TextField(
              key: const Key('management-bot-name'),
              controller: _name,
              autofocus: true,
              maxLength: 80,
              decoration: InputDecoration(
                labelText: context.tr('Name'),
                counterText: '',
              ),
              onChanged: (_) => setState(() {}),
              onSubmitted: (_) => _submit(),
            ),
          ),
        ],
      ),
      const SizedBox(height: AleraTokens.space12),
      Wrap(
        spacing: AleraTokens.space6,
        runSpacing: AleraTokens.space6,
        children: [
          for (final id in managementBotPictures.keys)
            Semantics(
              button: true,
              selected: id == _avatar,
              label: '${context.tr('Picture')} $id',
              child: InkWell(
                key: ValueKey('management-bot-picture-$id'),
                borderRadius: BorderRadius.circular(AleraTokens.radiusLg),
                onTap: () => setState(() => _avatar = id),
                child: Container(
                  padding: const EdgeInsets.all(AleraTokens.space4),
                  decoration: BoxDecoration(
                    borderRadius: BorderRadius.circular(AleraTokens.radiusLg),
                    border: Border.all(
                      color: id == _avatar
                          ? AleraTokens.accent
                          : Colors.transparent,
                    ),
                  ),
                  child: ManagementBotAvatar(
                    picture: id,
                    size: AleraTokens.space24,
                  ),
                ),
              ),
            ),
        ],
      ),
      const SizedBox(height: AleraTokens.space12),
      TextField(
        key: const Key('management-bot-purpose'),
        controller: _purpose,
        maxLength: 500,
        minLines: 3,
        maxLines: 6,
        decoration: InputDecoration(
          labelText: context.tr('Who It Is and What It Does'),
          hintText: context.tr(
            'Optional. You can also tell it in its first chat.',
          ),
          alignLabelWithHint: true,
        ),
      ),
      const SizedBox(height: AleraTokens.space8),
      _agentField(),
    ],
  );

  Widget _agentField() {
    final providers = _providers;
    if (providers == null || providers.isEmpty) {
      return Text(
        context.tr(
          _providersFailed || providers != null
              ? 'No Agent is ready to use. Install and sign in to one first.'
              : 'Checking available Agents…',
        ),
        style: Theme.of(context).textTheme.bodySmall
            ?.copyWith(color: AleraTokens.foregroundMuted),
      );
    }
    final saved = _provider;
    return AleraDropdownField<String>(
      key: const Key('management-bot-agent'),
      labelText: 'Agent for New Chats',
      value: saved,
      entries: [
        for (final id in {...providers, ?saved})
          AleraDropdownFieldEntry(
            value: id,
            label: managementBotProviderName(id),
            localizeLabel: false,
            enabled: providers.contains(id),
          ),
      ],
      onChanged: (value) => setState(() => _provider = value),
    );
  }
}
