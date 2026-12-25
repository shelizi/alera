import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/management_bots.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_rename_dialog.dart';
import 'package:flutter/material.dart';

Future<String?> showMobileBotChatRename(BuildContext context, String title) =>
    showDialog<String>(
      context: context,
      builder: (context) => AleraRenameDialog(
        title: managementText(context, 'Rename Chat'),
        labelText: managementText(context, 'Chat Name'),
        initialValue: title,
      ),
    );

/// Resolves with whether the Agent may read the purpose, or null for neither.
Future<bool?> showMobileBotPurposeChoice(
  BuildContext context,
  String purpose,
) => showDialog<bool>(
  context: context,
  builder: (context) => AlertDialog(
    title: const ManagementText('Share the Purpose With Its Agent?'),
    content: SingleChildScrollView(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: AleraTokens.spaceMd,
        children: [
          const ManagementText(
            'This Bot was saved when its purpose was only a local note. Bots now use it as their instructions.',
          ),
          Text(purpose),
        ],
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context, false),
        child: const ManagementText('Keep Private'),
      ),
      FilledButton(
        onPressed: () => Navigator.pop(context, true),
        child: const ManagementText('Share'),
      ),
    ],
  ),
);

Future<String?> showMobileBotAgentChoice(
  BuildContext context,
  List<String> agents,
) => showModalBottomSheet<String>(
  context: context,
  showDragHandle: true,
  isScrollControlled: true,
  useSafeArea: true,
  builder: (context) => ListView(
    shrinkWrap: true,
    children: [
      const Padding(
        padding: EdgeInsets.symmetric(horizontal: AleraTokens.spaceLg),
        child: ManagementText(
          'The new Agent reads the earlier conversation before it answers. Its model and mode start from their defaults.',
        ),
      ),
      for (final id in agents)
        ListTile(
          key: ValueKey('mobile-bot-agent-$id'),
          minTileHeight: AleraTokens.minTapTarget,
          title: Text(managementBotProviderName(id)),
          onTap: () => Navigator.pop(context, id),
        ),
    ],
  ),
);

/// Pops with the draft to save.
class MobileBotEditor extends StatefulWidget {
  const MobileBotEditor({
    super.key,
    required this.original,
    required this.agents,
  });
  final ManagementBot? original;
  final List<String> agents;
  @override
  State<MobileBotEditor> createState() => _MobileBotEditorState();
}

class _MobileBotEditorState extends State<MobileBotEditor> {
  late final _name = TextEditingController(text: widget.original?.name ?? '');
  late final _purpose = TextEditingController(
    text: widget.original?.purpose ?? '',
  );
  late var _avatar = widget.original?.avatar ?? managementBotIcons.keys.first;
  late var _agent = widget.original?.provider;

  @override
  void dispose() {
    _name.dispose();
    _purpose.dispose();
    super.dispose();
  }

  void _submit() => Navigator.pop<ManagementBotDraft>(context, (
    name: _name.text,
    purpose: _purpose.text,
    avatar: _avatar,
    provider: _agent,
  ));

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(
      title: ManagementText(widget.original == null ? 'New Bot' : 'Edit Bot'),
      actions: [
        TextButton(
          key: const Key('mobile-bot-save'),
          onPressed: _name.text.trim().isEmpty ? null : _submit,
          child: ManagementText(
            widget.original == null ? 'Create Bot' : 'Save Bot',
          ),
        ),
      ],
    ),
    body: SafeArea(
      child: ListView(
        padding: const EdgeInsets.all(AleraTokens.spaceLg),
        children: [
          TextField(
            key: const Key('mobile-bot-name'),
            controller: _name,
            maxLength: 80,
            decoration: InputDecoration(
              labelText: managementText(context, 'Name'),
            ),
            onChanged: (_) => setState(() {}),
          ),
          TextField(
            key: const Key('mobile-bot-purpose'),
            controller: _purpose,
            maxLength: 500,
            minLines: 3,
            maxLines: 6,
            decoration: InputDecoration(
              labelText: managementText(context, 'Who It Is and What It Does'),
              hintText: managementText(
                context,
                'Optional. You can also tell it in its first chat.',
              ),
              alignLabelWithHint: true,
            ),
          ),
          const SizedBox(height: AleraTokens.spaceMd),
          Wrap(
            spacing: AleraTokens.spaceXs,
            children: [
              for (final entry in managementBotIcons.entries)
                IconButton(
                  tooltip: '${managementText(context, 'Picture')} ${entry.key}',
                  isSelected: entry.key == _avatar,
                  style: IconButton.styleFrom(
                    backgroundColor: entry.key == _avatar
                        ? AleraTokens.accentSubtle
                        : null,
                  ),
                  icon: Icon(entry.value),
                  onPressed: () => setState(() => _avatar = entry.key),
                ),
            ],
          ),
          const SizedBox(height: AleraTokens.spaceMd),
          DropdownButtonFormField<String?>(
            initialValue: _agent,
            isExpanded: true,
            decoration: InputDecoration(
              labelText: managementText(context, 'Agent for New Chats'),
            ),
            items: [
              const DropdownMenuItem(
                child: ManagementText('Default Agent of the Computer'),
              ),
              for (final id in {...widget.agents, ?_agent})
                DropdownMenuItem(
                  value: id,
                  child: Text(managementBotProviderName(id)),
                ),
            ],
            onChanged: (value) => setState(() => _agent = value),
          ),
          if (widget.original == null) ...[
            const SizedBox(height: AleraTokens.spaceXl),
            const ManagementText('Browse Templates'),
            for (final template in managementBotTemplates)
              ListTile(
                contentPadding: EdgeInsets.zero,
                leading: Icon(managementBotIcons[template.avatar]),
                title: ManagementText(template.name),
                subtitle: ManagementText(
                  template.purpose,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                ),
                onTap: () => setState(() {
                  _name.text = managementText(context, template.name);
                  _purpose.text = managementText(context, template.purpose);
                  _avatar = template.avatar;
                }),
              ),
          ],
        ],
      ),
    ),
  );
}
