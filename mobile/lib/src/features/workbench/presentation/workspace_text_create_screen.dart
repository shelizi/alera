import 'dart:convert';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// Creates a new UTF-8 text file in the current directory, never overwriting
/// an existing path and never following a directory symlink on the host.
class WorkspaceTextCreateScreen extends ConsumerStatefulWidget {
  const WorkspaceTextCreateScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.directory,
  });

  final String hostId;
  final String workspaceId;
  final String directory;

  @override
  ConsumerState<WorkspaceTextCreateScreen> createState() =>
      _WorkspaceTextCreateScreenState();
}

class _WorkspaceTextCreateScreenState
    extends ConsumerState<WorkspaceTextCreateScreen> {
  static final Logger _logger = Logger('WorkspaceTextCreateScreen');
  final _name = TextEditingController();
  final _text = TextEditingController();
  bool _saving = false;
  bool _discarding = false;
  bool _confirmingDiscard = false;

  bool get _dirty => _name.text.isNotEmpty || _text.text.isNotEmpty;

  @override
  void dispose() {
    _name.dispose();
    _text.dispose();
    super.dispose();
  }

  Future<void> _create() async {
    if (_saving) return;
    final name = _name.text;
    if (!isSafeMobileWorkspaceFileName(name)) {
      _showError('Use one valid file name, without path separators.');
      return;
    }
    if (utf8.encode(_text.text).length > maxMobileWorkspaceTextEditBytes ||
        _text.text.contains('\u0000')) {
      _showError('Only UTF-8 text up to 256 KiB, without NUL characters.');
      return;
    }
    final relativePath = widget.directory.isEmpty
        ? name
        : '${widget.directory}/$name';
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const MobileText('Create new file on host?'),
        content: Text(
          mobileText(
            context,
            'Create {path}? A file with the same name will not be replaced.',
            {'path': relativePath},
          ),
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: const MobileText('Create'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    setState(() => _saving = true);
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      await client.createWorkspaceText(
        workspaceId: widget.workspaceId,
        relativePath: relativePath,
        text: _text.text,
      );
      if (!mounted) return;
      setState(() => _discarding = true);
      Navigator.of(context).pop(relativePath);
    } on MobileRuntimeConflictException catch (error, trace) {
      _logger.warning('Mobile file creation conflict', error, trace);
      if (mounted) {
        _showError('This filename already exists on the host. Choose another.');
      }
    } on Object catch (error, trace) {
      _logger.warning('Mobile file creation failed', error, trace);
      if (mounted) {
        _showError('Create failed. Check the host connection and retry.');
      }
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  void _showError(String message) {
    ScaffoldMessenger.of(context)
        .showSnackBar(SnackBar(content: Text(mobileText(context, message))));
  }

  Future<void> _confirmDiscard() async {
    if (_saving || _confirmingDiscard || !mounted) return;
    _confirmingDiscard = true;
    try {
      final discard = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: const MobileText('Discard new file draft?'),
          content: const MobileText(
            'The filename and unsaved text will be lost.',
          ),
          actions: <Widget>[
            TextButton(
              onPressed: () => Navigator.of(context).pop(false),
              child: const MobileText('Keep editing'),
            ),
            FilledButton(
              onPressed: () => Navigator.of(context).pop(true),
              child: const MobileText('Discard'),
            ),
          ],
        ),
      );
      if (discard == true &&
          mounted &&
          ModalRoute.of(context)?.isCurrent == true) {
        setState(() => _discarding = true);
        Navigator.of(context).pop();
      }
    } finally {
      _confirmingDiscard = false;
    }
  }

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: _discarding || (!_saving && !_dirty),
    onPopInvokedWithResult: (didPop, _) {
      if (!didPop && mounted && !_saving) _confirmDiscard();
    },
    child: Scaffold(
      appBar: AppBar(
        title: const MobileText('New text file'),
        actions: <Widget>[
          if (_saving)
            const Padding(
              padding: AleraTokens.contentPadding,
              child: CircularProgressIndicator(),
            )
          else
            IconButton(
              tooltip: mobileText(context, 'Create text file'),
              icon: const Icon(Icons.note_add_outlined),
              onPressed: _create,
            ),
        ],
      ),
      body: SafeArea(
        child: Padding(
          padding: AleraTokens.contentPadding,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              Text(
                mobileText(
                  context,
                  'Folder: /{path} · no overwrites · max 256 KiB',
                  {'path': widget.directory},
                ),
                style: Theme.of(context).textTheme.bodySmall,
              ),
              const SizedBox(height: 8),
              TextField(
                controller: _name,
                readOnly: _saving,
                textInputAction: TextInputAction.next,
                decoration: InputDecoration(
                  label: const MobileText('File name'),
                  hintText: 'notes.md',
                  border: const OutlineInputBorder(),
                ),
                onChanged: (_) => setState(() {}),
              ),
              const SizedBox(height: 12),
              Expanded(
                child: TextField(
                  controller: _text,
                  expands: true,
                  maxLines: null,
                  minLines: null,
                  readOnly: _saving,
                  keyboardType: TextInputType.multiline,
                  textAlignVertical: TextAlignVertical.top,
                  style: Theme.of(context).textTheme.bodyMedium
                      ?.copyWith(fontFamily: AleraTokens.monoFontFamily),
                  decoration: InputDecoration(
                    label: const MobileText('Text content'),
                    alignLabelWithHint: true,
                    border: const OutlineInputBorder(),
                  ),
                  onChanged: (_) => setState(() {}),
                ),
              ),
            ],
          ),
        ),
      ),
    ),
  );
}
