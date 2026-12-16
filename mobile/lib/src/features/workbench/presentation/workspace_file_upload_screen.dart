import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename.dart';
import 'package:alera_mobile/src/features/workbench/application/prompt_attachment_providers.dart';
import 'package:alera_mobile/src/features/workbench/infra/prompt_file_picker.dart';
import 'package:alera_mobile/src/features/workbench/infra/workspace_batch_file_picker.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_batch_upload_screen.dart';
import 'package:alera_mobile/src/features/workbench/infra/local_workspace_directory_places_repository.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Choose the local source, review the exact new filename on the Host, then
/// explicitly upload. Never silently overwrite or retry an uncertain commit.
class WorkspaceFileUploadScreen extends ConsumerStatefulWidget {
  const WorkspaceFileUploadScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.directory,
    required this.client,
    required this.isCurrent,
    required this.onCommitAttempted,
  });
  final String hostId;
  final String workspaceId;
  final String directory;
  final MobileRuntimeClient client;
  final bool Function() isCurrent;
  final VoidCallback onCommitAttempted;

  @override
  ConsumerState<WorkspaceFileUploadScreen> createState() =>
      _WorkspaceFileUploadScreenState();
}

class _WorkspaceFileUploadScreenState
    extends ConsumerState<WorkspaceFileUploadScreen> {
  final _name = TextEditingController();
  Timer? _guard;
  PromptFile? _source;
  MobileWorkspaceUploadReview? _review;
  MobileWorkspaceUploadReceipt? _receipt;
  bool _busy = false;
  bool _uploading = false;
  bool _committing = false;
  bool _retired = false;
  bool _uncertain = false;
  int _epoch = 0;
  int _received = 0;
  String? _notice;

  bool get _current => mounted && !_retired && widget.isCurrent();
  bool get _validName =>
      isSafeMobileWorkspaceFileName(_name.text) &&
      utf8.encode(_name.text).length <= 255 &&
      validWorkspaceDirectoryPlace(
        widget.directory.isEmpty
            ? _name.text
            : '${widget.directory}/${_name.text}',
      );
  bool get _eligible =>
      _source != null &&
      _source!.sizeBytes >= 0 &&
      _source!.sizeBytes <= maxMobileWorkspaceUploadBytes &&
      _validName;

  @override
  void initState() {
    super.initState();
    _guard = Timer.periodic(
      const Duration(milliseconds: 400),
      (_) => _checkScope(),
    );
  }

  void _checkScope() {
    if (mounted && !_retired && !widget.isCurrent()) {
      setState(() {
        _retired = true;
        _epoch++;
        _review = null;
        if (_committing) _uncertain = true;
        _notice = _uncertain
            ? 'Upload result is unconfirmed. Refresh the original Host folder before retrying.'
            : 'Host or folder changed. Reopen the upload screen.';
      });
      _guard?.cancel();
    }
  }

  @override
  void dispose() {
    _retired = true;
    _epoch++;
    _guard?.cancel();
    _name.dispose();
    super.dispose();
  }

  Future<void> _pick() async {
    if (!_current || _busy || _receipt != null || _uncertain) return;
    final epoch = ++_epoch;
    setState(() {
      _busy = true;
      _notice = null;
    });
    try {
      final file = await ref.read(promptFilePickerProvider).pickFile();
      if (!_current || _epoch != epoch || file == null) return;
      setState(() {
        _source = file;
        _name.text = file.name;
        _review = null;
        _received = 0;
        if (file.sizeBytes < 0 ||
            file.sizeBytes > maxMobileWorkspaceUploadBytes) {
          _notice = 'Choose a file up to 64 MiB.';
        }
      });
    } on Object {
      if (_current && _epoch == epoch) {
        setState(() => _notice = 'Could not read the selected device file.');
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _pickBatch() async {
    if (!_current || _busy || _receipt != null || _uncertain) return;
    final epoch = ++_epoch;
    setState(() {
      _busy = true;
      _notice = null;
    });
    var attempted = false;
    try {
      final files = await ref
          .read(workspaceBatchFilePickerProvider)
          .pickFiles();
      if (!mounted || !_current || _epoch != epoch || files.isEmpty) return;
      if (files.length > maxMobileWorkspaceBatchUploadFiles) {
        throw const WorkspaceBatchSelectionLimit();
      }
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => WorkspaceBatchUploadScreen(
            hostId: widget.hostId,
            workspaceId: widget.workspaceId,
            directory: widget.directory,
            client: widget.client,
            files: List.unmodifiable(files),
            isCurrent: () => _current && _epoch == epoch,
            onCommitAttempted: () {
              attempted = true;
              widget.onCommitAttempted();
            },
          ),
        ),
      );
    } on WorkspaceBatchSelectionLimit {
      if (_current && _epoch == epoch) {
        setState(() => _notice = 'Choose up to 50 files at a time.');
      }
    } on Object {
      if (_current && _epoch == epoch) {
        setState(() => _notice = 'Could not read the selected device files.');
      }
    } finally {
      if (mounted) {
        setState(() => _busy = false);
        // Once a batch may have published a file, return directly to Explorer
        // so it refreshes rather than allowing an upload against an old view.
        if (attempted && Navigator.of(context).canPop()) {
          Navigator.of(context).pop();
        }
      }
    }
  }

  Future<void> _reviewDestination() async {
    final source = _source;
    if (!_current ||
        _busy ||
        !_eligible ||
        source == null ||
        _receipt != null ||
        _uncertain) {
      return;
    }
    final name = _name.text;
    final epoch = ++_epoch;
    setState(() {
      _busy = true;
      _review = null;
      _notice = null;
    });
    try {
      final review = await widget.client.reviewWorkspaceUpload(
        workspaceId: widget.workspaceId,
        relativeDirectory: widget.directory,
        name: name,
        sizeBytes: source.sizeBytes,
      );
      if (!_current || _epoch != epoch) return;
      if (review.workspaceId != widget.workspaceId ||
          review.relativeDirectory != widget.directory ||
          review.name != name ||
          review.sizeBytes != source.sizeBytes) {
        throw const FormatException('Upload review scope differs.');
      }
      setState(() => _review = review);
    } on MobileRuntimeConflictException catch (error) {
      if (_current && _epoch == epoch) {
        setState(
          () => _notice = error.code == 'mobile_workspace_upload_exists'
              ? 'A file or folder already has this name. Enter a different name and review again.'
              : 'Destination review failed. Refresh the folder and try again.',
        );
      }
    } on Object {
      if (_current && _epoch == epoch) {
        setState(
          () => _notice =
              'Destination could not be reviewed. No file was uploaded.',
        );
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _upload() async {
    final source = _source;
    final review = _review;
    if (!_current ||
        _busy ||
        !_eligible ||
        source == null ||
        review == null ||
        review.name != _name.text ||
        review.sizeBytes != source.sizeBytes ||
        _uncertain ||
        _receipt != null) {
      return;
    }
    final epoch = ++_epoch;
    bool current() => _current && _epoch == epoch;
    setState(() {
      _busy = true;
      _uploading = true;
      _committing = false;
      _received = 0;
      _notice = null;
    });
    try {
      final result = await widget.client.uploadWorkspaceFile(
        review: review,
        openRead: source.openRead,
        isCurrent: current,
        onProgress: (bytes, _) {
          if (current()) setState(() => _received = bytes);
        },
        onCommitting: () {
          if (!current()) return;
          setState(() => _committing = true);
          widget.onCommitAttempted();
        },
      );
      if (current()) {
        if (result.relativePath != review.relativePath ||
            result.sizeBytes != review.sizeBytes) {
          throw const WorkspaceUploadUnconfirmed();
        }
        setState(() {
          _receipt = result;
          _notice =
              'Upload complete. The Host confirmed the exact file and SHA-256.';
        });
      }
    } on WorkspaceUploadCancelled {
      // Cancel/scope retirement already provides the notice.
    } on WorkspaceUploadUnconfirmed {
      if (mounted) {
        setState(() {
          _uncertain = true;
          _review = null;
          _notice = 'Upload result is unconfirmed. Return to Explorer and refresh before retrying.';
        });
      }
    } on Object {
      if (current()) {
        setState(() {
          _review = null;
          _notice =
              'Upload stopped. Review the destination again before retrying.';
        });
      }
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _uploading = false;
          _committing = false;
        });
      }
    }
  }

  void _cancel() {
    if (!_uploading || _committing) return;
    setState(() {
      _epoch++;
      _review = null;
      _notice = 'Upload cancelled. No completion request was sent.';
    });
  }

  String _size(int bytes) => bytes < 1024
      ? '$bytes B'
      : bytes < 1024 * 1024
      ? '${(bytes / 1024).toStringAsFixed(1)} KiB'
      : '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MiB';

  @override
  Widget build(BuildContext context) {
    ref.listen(
      hostConnectionControllerProvider(widget.hostId),
      (_, _) => _checkScope(),
    );
    final source = _source;
    final receipt = _receipt;
    final review = _review;
    final locked = !_current || _busy || receipt != null || _uncertain;
    return PopScope(
      canPop: !_committing,
      child: Scaffold(
        appBar: AppBar(title: const MobileText('Upload from device')),
        body: SafeArea(
          child: ListView(
            padding: const EdgeInsets.all(16),
            children: [
              const Icon(Icons.upload_file_outlined, size: 48),
              const SizedBox(height: 12),
              const MobileText('Destination folder'),
              SelectableText('/${widget.directory}'),
              const SizedBox(height: 12),
              OutlinedButton.icon(
                onPressed: locked ? null : _pick,
                icon: const Icon(Icons.folder_open),
                label: Text(
                  source == null
                      ? mobileText(context, 'Choose file')
                      : mobileText(context, 'Choose another file'),
                ),
              ),
              if (source == null)
                OutlinedButton.icon(
                  key: const ValueKey('workspace-upload-multiple'),
                  onPressed: locked ? null : _pickBatch,
                  icon: const Icon(Icons.file_copy_outlined),
                  label: const MobileText('Choose multiple files'),
                ),
              if (source != null) ...[
                Text(source.name),
                Text(_size(source.sizeBytes)),
                const SizedBox(height: 12),
                TextField(
                  key: const ValueKey('workspace-upload-name'),
                  controller: _name,
                  enabled: !locked,
                  decoration: InputDecoration(
                    labelText: mobileText(context, 'Destination filename'),
                    errorText: _validName
                        ? null
                        : mobileText(context, 'Enter a safe filename'),
                    border: const OutlineInputBorder(),
                  ),
                  onChanged: (_) => setState(() {
                    _review = null;
                    _notice = null;
                  }),
                ),
                const SizedBox(height: 8),
                const MobileText(
                  'Creates a new file only. Existing files are never replaced. Up to 64 MiB.',
                ),
                const SizedBox(height: 12),
                if (_uploading) ...[
                  LinearProgressIndicator(
                    value: _committing || source.sizeBytes == 0
                        ? null
                        : _received / source.sizeBytes,
                  ),
                  Text(
                    _committing
                        ? mobileText(
                            context,
                            'Verifying SHA-256 and publishing…',
                          )
                        : '${_size(_received)} / ${_size(source.sizeBytes)}',
                  ),
                  TextButton(
                    onPressed: _committing ? null : _cancel,
                    child: const MobileText('Cancel upload'),
                  ),
                ] else if (receipt != null) ...[
                  const Icon(Icons.check_circle_outline, size: 32),
                  SelectableText(receipt.relativePath),
                  FilledButton(
                    onPressed: () => Navigator.of(context).pop(),
                    child: const MobileText('Done'),
                  ),
                ] else if (!_uncertain && _current) ...[
                  if (review == null)
                    FilledButton.icon(
                      key: const ValueKey('workspace-upload-review'),
                      onPressed: locked || !_eligible
                          ? null
                          : _reviewDestination,
                      icon: const Icon(Icons.fact_check_outlined),
                      label: const MobileText('Review destination'),
                    )
                  else ...[
                    const MobileText('Reviewed destination'),
                    SelectableText(review.relativePath),
                    FilledButton.icon(
                      key: const ValueKey('workspace-upload-confirm'),
                      onPressed: locked ? null : _upload,
                      icon: const Icon(Icons.upload),
                      label: const MobileText('Upload file'),
                    ),
                  ],
                ],
              ],
              if (_busy && !_uploading) const LinearProgressIndicator(),
              if (_notice != null)
                Padding(
                  padding: const EdgeInsets.only(top: 12),
                  child: MobileText(_notice!),
                ),
            ],
          ),
        ),
      ),
    );
  }
}
