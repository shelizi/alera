import 'dart:async';
import 'dart:io';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_archive.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_archive_download.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:path_provider/path_provider.dart';
import 'package:share_plus/share_plus.dart';

/// Export a reviewed immutable commit to the phone, then use the native share
/// sheet to save it or send it. No output path is accepted by the Host.
class WorkspaceGitArchiveScreen extends ConsumerStatefulWidget {
  const WorkspaceGitArchiveScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.targetOid,
    required this.targetLabel,
    this.tag,
    this.temporaryDirectory,
  });
  final String hostId;
  final String workspaceId;
  final String targetOid;
  final String targetLabel;
  final MobileGitSelectedTag? tag;
  final Future<Directory> Function()? temporaryDirectory;

  @override
  ConsumerState<WorkspaceGitArchiveScreen> createState() =>
      _WorkspaceGitArchiveScreenState();
}

class _WorkspaceGitArchiveScreenState
    extends ConsumerState<WorkspaceGitArchiveScreen> {
  MobileGitArchiveFormat _format = MobileGitArchiveFormat.zip;
  bool _busy = false;
  bool _cancel = false;
  bool _sharing = false;
  int _received = 0;
  int? _total;
  String? _notice;
  File? _ready;
  Directory? _directory;

  bool _current(MobileRuntimeClient client) =>
      mounted &&
      identical(
        ref.read(hostConnectionControllerProvider(widget.hostId)).value,
        client,
      );

  Future<void> _cleanup() async {
    final directory = _directory;
    _directory = null;
    if (directory != null) {
      try {
        await directory.delete(recursive: true);
      } on FileSystemException {
        /* OS temporary cache. */
      }
    }
  }

  @override
  void dispose() {
    _cancel = true;
    unawaited(_cleanup());
    super.dispose();
  }

  Future<void> _start() async {
    if (_busy || _sharing) return;
    final format = _format;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const MobileText('Export Git archive?'),
        scrollable: true,
        content: Text(
          mobileText(
            context,
            '{target}\n\nCommit: {oid}\n\nDownload a {format} of the selected committed tree. Uncommitted and untracked files are excluded.',
            {
              'target': widget.targetLabel,
              'oid': widget.targetOid,
              'format': format.name.toUpperCase(),
            },
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const MobileText('Export'),
          ),
        ],
      ),
    );
    if (!mounted || confirmed != true || _busy || _sharing) return;
    setState(() {
      _busy = true;
      _cancel = false;
      _ready = null;
      _received = 0;
      _total = null;
      _notice = 'Preparing archive on Host…';
    });
    MobileRuntimeClient? client;
    MobileGitArchiveReceipt? receipt;
    try {
      await _cleanup();
      final connection = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      client = connection;
      if (!_current(connection) || !connection.supportsWorkspaceGitArchive) {
        throw StateError('Git archive unavailable');
      }
      if (_cancel) throw const MobileGitArchiveCancelled();
      final archive = await connection.startWorkspaceGitArchive(
        workspaceId: widget.workspaceId,
        targetOid: widget.targetOid,
        format: format,
        tag: widget.tag,
      );
      receipt = archive;
      if (!_current(connection) || _cancel) {
        throw const MobileGitArchiveCancelled();
      }
      final root = await (widget.temporaryDirectory ?? getTemporaryDirectory)();
      final directory = await root.createTemp('alera-git-export-');
      if (!mounted || _cancel) {
        await directory.delete(recursive: true);
        throw const MobileGitArchiveCancelled();
      }
      _directory = directory;
      final output = File(
        '${directory.path}${Platform.pathSeparator}${archive.fileName}',
      );
      setState(() {
        _total = archive.totalBytes;
        _notice = 'Downloading archive…';
      });
      await downloadMobileGitArchive(
        receipt: archive,
        output: output,
        read: (offset) => connection.readWorkspaceGitArchive(archive, offset),
        cancelled: () => _cancel || !_current(connection),
        onProgress: (bytes) {
          if (mounted) setState(() => _received = bytes);
        },
      );
      if (_cancel || !_current(connection)) {
        throw const MobileGitArchiveCancelled();
      }
      if (mounted) {
        setState(() {
          _ready = output;
          _notice = 'Archive verified. Ready to save or share.';
        });
      }
    } on MobileGitArchiveCancelled {
      await _cleanup();
      if (mounted) setState(() => _notice = 'Export cancelled.');
    } on Object {
      await _cleanup();
      if (mounted) {
        setState(
          () => _notice = 'Could not export or verify the archive. No partial file was saved.',
        );
      }
    } finally {
      if (client != null && receipt != null) {
        try {
          await client.releaseWorkspaceGitArchive(receipt);
        } on Object {
          /* Host TTL cleans it up. */
        }
      }
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _share() async {
    final file = _ready;
    if (file == null || _busy || _sharing) return;
    final render = context.findRenderObject();
    setState(() => _sharing = true);
    try {
      await SharePlus.instance.share(
        ShareParams(
          files: [XFile(file.path)],
          subject: mobileText(context, 'Git archive {id}', {
            'id': widget.targetOid.substring(0, 12),
          }),
          sharePositionOrigin: render is RenderBox && render.hasSize
              ? render.localToGlobal(Offset.zero) & render.size
              : null,
        ),
      );
    } on Object {
      if (mounted) {
        setState(() => _notice = 'Could not open the share sheet. Try again.');
      }
    } finally {
      if (mounted) setState(() => _sharing = false);
    }
  }

  String _size(int bytes) => bytes < 1024
      ? '$bytes B'
      : bytes < 1024 * 1024
      ? '${(bytes / 1024).toStringAsFixed(1)} KiB'
      : '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MiB';

  @override
  Widget build(BuildContext context) {
    final total = _total;
    final connection = ref.watch(
      hostConnectionControllerProvider(widget.hostId),
    );
    final canExport = connection.value?.supportsWorkspaceGitArchive == true;
    return PopScope(
      canPop: !_busy && !_sharing,
      child: Scaffold(
        appBar: AppBar(title: const MobileText('Export Git archive')),
        body: SafeArea(
          child: ListView(
            padding: const EdgeInsets.all(16),
            children: [
              Text(
                widget.targetLabel,
                style: Theme.of(context).textTheme.titleMedium,
              ),
              const SizedBox(height: 8),
              SelectableText(widget.targetOid),
              const SizedBox(height: 16),
              const MobileText('Archive format'),
              const SizedBox(height: 8),
              SegmentedButton<MobileGitArchiveFormat>(
                segments: const [
                  ButtonSegment(
                    value: MobileGitArchiveFormat.zip,
                    label: Text('ZIP'),
                  ),
                  ButtonSegment(
                    value: MobileGitArchiveFormat.tar,
                    label: Text('TAR'),
                  ),
                ],
                selected: {_format},
                onSelectionChanged: _busy || _sharing
                    ? null
                    : (selected) => setState(() => _format = selected.single),
              ),
              const SizedBox(height: 12),
              const MobileText(
                'Only the selected committed tree is exported. Maximum archive size: 64 MiB.',
              ),
              const SizedBox(height: 16),
              if (!canExport && !_busy)
                Text(
                  connection.isLoading
                      ? mobileText(context, 'Connecting to Host…')
                      : mobileText(
                          context,
                          'Git archive export requires a connected, updated Host.',
                        ),
                ),
              if (_busy) ...[
                LinearProgressIndicator(
                  value: total == null ? null : _received / total,
                ),
                if (total != null)
                  Text('${_size(_received)} / ${_size(total)}'),
                OutlinedButton(
                  onPressed: _cancel
                      ? null
                      : () => setState(() {
                          _cancel = true;
                          _notice = 'Cancelling export…';
                        }),
                  child: Text(
                    _cancel
                        ? mobileText(context, 'Cancelling…')
                        : mobileText(context, 'Cancel export'),
                  ),
                ),
              ],
              if (_notice != null)
                Padding(
                  padding: const EdgeInsets.symmetric(vertical: 8),
                  child: MobileText(_notice!),
                ),
              if (_ready != null && !_busy) ...[
                ListTile(
                  contentPadding: EdgeInsets.zero,
                  leading: const Icon(Icons.archive_outlined),
                  title: Text(_ready!.uri.pathSegments.last),
                  subtitle: Text(_size(total ?? 0)),
                ),
                FilledButton.icon(
                  onPressed: _sharing ? null : _share,
                  icon: const Icon(Icons.share),
                  label: const MobileText('Save or share archive'),
                ),
              ],
              FilledButton.icon(
                onPressed: _busy || _sharing || !canExport ? null : _start,
                icon: const Icon(Icons.download),
                label: Text(
                  _ready == null
                      ? mobileText(context, 'Download archive')
                      : mobileText(context, 'Export again'),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
