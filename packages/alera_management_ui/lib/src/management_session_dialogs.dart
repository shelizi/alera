import 'dart:convert';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';

/// Shown when the only conversation on this page was archived or removed.
class ManagementGoneChat extends StatelessWidget {
  const ManagementGoneChat({super.key});

  @override
  Widget build(BuildContext context) => const Center(
    child: Padding(
      padding: EdgeInsets.all(24),
      child: ManagementText(
        'This chat was archived or removed, so it cannot be shown here. Archived chats are listed in Management Agent.',
        textAlign: TextAlign.center,
      ),
    ),
  );
}

/// Asks for a title, an Agent, and whether the management MCP is on.
class ManagementCreateSessionDialog extends StatefulWidget {
  const ManagementCreateSessionDialog({
    super.key,
    required this.providers,
    required this.defaultProvider,
    required this.mcpEnabled,
    this.mcpAllowed = true,
  });

  final bool mcpAllowed;
  final List<ManagementJson> providers;
  final String? defaultProvider;
  final bool mcpEnabled;

  @override
  State<ManagementCreateSessionDialog> createState() =>
      _ManagementCreateSessionDialogState();
}

class _ManagementCreateSessionDialogState
    extends State<ManagementCreateSessionDialog> {
  final _title = TextEditingController();
  String get _submittedTitle =>
      _title.text.trim().isEmpty ? 'New session' : _title.text.trim();
  bool get _titleValid =>
      utf8.encode(_submittedTitle).length <= 256 &&
      !_submittedTitle.runes.any((c) => c <= 31 || (c >= 127 && c <= 159));
  String? _provider;
  late bool _mcp;

  @override
  void initState() {
    super.initState();
    _mcp = widget.mcpEnabled;
    _provider =
        widget.providers.any((p) => p['provider'] == widget.defaultProvider)
        ? widget.defaultProvider
        : null;
  }

  @override
  void dispose() {
    _title.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const ManagementText('New management session'),
      content: SizedBox(
        width: 340,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            TextField(
              controller: _title,
              maxLength: 80,
              onChanged: (_) => setState(() {}),
              decoration: InputDecoration(
                labelText: managementText(context, 'Session title'),
                hintText: managementText(context, 'New session'),
                helperText: managementText(
                  context,
                  'Leave blank for Agent-generated title.',
                ),
                helperMaxLines: 3,
                errorText: _titleValid
                    ? null
                    : managementText(
                        context,
                        'Title must be at most 256 UTF-8 bytes and contain no control characters.',
                      ),
                errorMaxLines: 3,
              ),
            ),
            DropdownButtonFormField<String>(
              initialValue: _provider,
              isExpanded: true,
              decoration: InputDecoration(
                labelText: managementText(context, 'Agent'),
              ),
              items: [
                for (final p in widget.providers)
                  DropdownMenuItem(
                    value: p['provider'] as String,
                    child: Text(
                      "${p['provider']}${p['available'] == false ? ' (${managementText(context, 'adapter not found')})' : ''}",
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
              ],
              onChanged: (id) => setState(() => _provider = id),
            ),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: const ManagementText('Management MCP'),
              value: _mcp,
              onChanged: widget.mcpAllowed
                  ? (v) => setState(() => _mcp = v)
                  : null,
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const ManagementText('Cancel'),
        ),
        FilledButton(
          onPressed: _provider == null || !_titleValid
              ? null
              : () => Navigator.pop(context, {
                  'provider': _provider,
                  'title': _submittedTitle,
                  'mcpEnabled': _mcp,
                }),
          child: const ManagementText('Create'),
        ),
      ],
    );
  }
}

/// Asks for a new title. An empty title cannot be saved.
class ManagementRenameSessionDialog extends StatefulWidget {
  const ManagementRenameSessionDialog({super.key, required this.title});

  final String title;

  @override
  State<ManagementRenameSessionDialog> createState() =>
      _ManagementRenameSessionDialogState();
}

class _ManagementRenameSessionDialogState
    extends State<ManagementRenameSessionDialog> {
  late final TextEditingController _title;

  @override
  void initState() {
    super.initState();
    _title = TextEditingController(text: widget.title);
  }

  @override
  void dispose() {
    _title.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const ManagementText('Rename session'),
    content: TextField(
      controller: _title,
      maxLength: 80,
      autofocus: true,
      onChanged: (_) => setState(() {}),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: const ManagementText('Cancel'),
      ),
      FilledButton(
        onPressed: _title.text.trim().isEmpty
            ? null
            : () => Navigator.pop(context, _title.text.trim()),
        child: const ManagementText('Save'),
      ),
    ],
  );
}
