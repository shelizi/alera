import 'dart:convert';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename.dart';
import 'package:flutter/material.dart';

/// Create is an explicit confirmation, not an automatic retry. The caller
/// rechecks the authenticated workspace/directory before dispatching.
Future<String?> showMobileCreateFolderDialog(
  BuildContext context, {
  required String directory,
  required Future<String> Function(String name) create,
}) => showDialog<String>(
  context: context,
  barrierDismissible: false,
  builder: (_) => _CreateFolderDialog(directory: directory, create: create),
);

class _CreateFolderDialog extends StatefulWidget {
  const _CreateFolderDialog({required this.directory, required this.create});

  final String directory;
  final Future<String> Function(String name) create;

  @override
  State<_CreateFolderDialog> createState() => _CreateFolderDialogState();
}

class _CreateFolderDialogState extends State<_CreateFolderDialog> {
  String _name = '';
  String? _error;
  bool _saving = false;

  bool get _valid =>
      isSafeMobileWorkspaceFileName(_name) && utf8.encode(_name).length <= 255;

  Future<void> _submit() async {
    if (_saving || !_valid) return;
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      final path = await widget.create(_name);
      if (mounted) Navigator.of(context).pop(path);
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _error = error.toString();
          _saving = false;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final target = widget.directory.isEmpty
        ? '/$_name'
        : '/${widget.directory}/$_name';
    return PopScope(
      canPop: !_saving,
      child: AlertDialog(
        scrollable: true,
        title: const MobileText('New folder'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              mobileText(context, 'Parent: /{path}', {
                'path': widget.directory,
              }),
            ),
            const SizedBox(height: 12),
            TextFormField(
              autofocus: true,
              enabled: !_saving,
              maxLength: 255,
              textInputAction: TextInputAction.done,
              onChanged: (value) => setState(() {
                _name = value;
                _error = null;
              }),
              onFieldSubmitted: (_) => _submit(),
              decoration: InputDecoration(
                labelText: mobileText(context, 'Folder name'),
                errorText: _name.isNotEmpty && !_valid
                    ? mobileText(
                        context,
                        'Use one safe folder name (up to 255 UTF-8 bytes).',
                      )
                    : null,
                border: const OutlineInputBorder(),
              ),
            ),
            if (_name.isNotEmpty)
              Text(
                mobileText(context, 'Create: {path}', {'path': target}),
                maxLines: 3,
                overflow: TextOverflow.ellipsis,
              ),
            if (_error != null)
              Text(
                _error!,
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            if (_saving) const LinearProgressIndicator(),
            const MobileText(
              'Existing files and folders will not be replaced.',
            ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: _saving ? null : () => Navigator.of(context).pop(),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed: !_saving && _valid ? _submit : null,
            child: const MobileText('Create folder'),
          ),
        ],
      ),
    );
  }
}
