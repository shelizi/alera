import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:flutter/material.dart';

/// Chooses the tags of one workspace, and creates new ones.
class const WorkspaceTagsDialog({
  super.key,
  required final MobileRuntimeClient client,
  required final WorkspaceSummary workspace,
  required final List<WorkspaceTagSummary> tags,
}) extends StatefulWidget {
  @override
  State<WorkspaceTagsDialog> createState() => _WorkspaceTagsDialogState();
}

class _WorkspaceTagsDialogState extends State<WorkspaceTagsDialog> {
  final _name = TextEditingController();
  late final _tags = [...widget.tags];
  late final _chosen = {...widget.workspace.tagIds};
  bool _busy = false;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _run(Future<void> Function() action) async {
    setState(() => _busy = true);
    try {
      await action();
    } on Object catch (error) {
      if (mounted) showError(context, error);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _create() => _run(() async {
    final name = _name.text.trim();
    if (name.isEmpty) return;
    final tag = await widget.client.createWorkspaceTag(name);
    if (!mounted) return;
    _name.clear();
    setState(() {
      if (!_tags.any((known) => known.id == tag.id)) _tags.add(tag);
      _chosen.add(tag.id);
    });
  });

  Future<void> _save() => _run(() async {
    await widget.client.setWorkspaceTags(widget.workspace.id, _chosen.toList());
    if (mounted) Navigator.of(context).pop();
  });

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(
      context.tr('Tags of {workspace}', {'workspace': widget.workspace.name}),
    ),
    content: SizedBox(
      width: AleraWebTokens.dialogWidth,
      child: Column(
        mainAxisSize: .min,
        crossAxisAlignment: .stretch,
        spacing: AleraTokens.space12,
        children: [
          Wrap(
            spacing: AleraTokens.space8,
            runSpacing: AleraTokens.space8,
            children: [
              for (final tag in _tags)
                FilterChip(
                  label: Text(tag.name),
                  selected: _chosen.contains(tag.id),
                  onSelected: (chosen) => setState(
                    () => chosen ? _chosen.add(tag.id) : _chosen.remove(tag.id),
                  ),
                ),
            ],
          ),
          TextField(
            controller: _name,
            enabled: !_busy,
            decoration: InputDecoration(labelText: context.tr('New Tag')),
            onSubmitted: (_) => _create(),
          ),
        ],
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Tr('Cancel'),
      ),
      FilledButton(onPressed: _busy ? null : _save, child: const Tr('Save')),
    ],
  );
}
