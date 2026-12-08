import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_workspace_entry_details.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_image_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_media_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_thumbnail_loader.dart';
import 'package:flutter/material.dart';

enum WorkspaceFileDetailsAction { open, copyPath, copyAbsolutePath, exportFile }

class WorkspaceFileDetailsSheet extends StatefulWidget {
  const WorkspaceFileDetailsSheet({
    super.key,
    required this.entry,
    required this.read,
    required this.isCurrent,
    this.thumbnail,
    this.hostPreview,
    this.hostMediaPreview,
    this.canExport = false,
    this.loadHostDetails,
    this.includeHidden = false,
  });

  final MobileWorkspaceDirectoryEntry entry;
  final WorkspaceThumbnailRead read;
  final WorkspaceHostImagePreview? hostPreview;
  final WorkspaceHostMediaPreview? hostMediaPreview;
  final bool Function() isCurrent;
  final Future<MobileWorkspaceThumbnail?>? thumbnail;
  final bool canExport;
  final Future<WorkspaceEntryDetails> Function(bool calculateContents)?
  loadHostDetails;
  final bool includeHidden;

  @override
  State<WorkspaceFileDetailsSheet> createState() =>
      _WorkspaceFileDetailsSheetState();
}

class _WorkspaceFileDetailsSheetState extends State<WorkspaceFileDetailsSheet> {
  MobileWorkspaceThumbnail? _preview;
  bool _loading = false;
  String? _error;
  WorkspaceEntryDetails? _hostDetails;
  bool _detailsBusy = false;
  bool _retired = false;
  String? _detailsError;
  Timer? _scopeGuard;

  bool get _current => !_retired && widget.isCurrent();

  MobileWorkspaceDirectoryEntry get _entry => widget.entry;
  bool get _isImage =>
      !_entry.isDirectory && isWorkspaceRasterImage(_entry.relativePath);
  bool get _canImagePreview =>
      _isImage &&
      _entry.sizeBytes > 0 &&
      _entry.sizeBytes <=
          (widget.hostPreview == null
              ? maxMobileWorkspaceImagePreviewBytes
              : maxHostImagePreviewSourceBytes);
  WorkspaceMediaFormat? get _mediaFormat => _entry.isDirectory
      ? null
      : WorkspaceMediaFormat.forPath(_entry.relativePath);
  int get _mediaEdge => _mediaFormat?.video == true ? 384 : 0;
  bool get _canMediaPreview =>
      widget.hostMediaPreview != null &&
      _mediaFormat != null &&
      canRequestWorkspaceMediaPreview(_entry, _mediaEdge);
  bool get _canPreview => _canImagePreview || _canMediaPreview;

  @override
  void initState() {
    super.initState();
    if (widget.loadHostDetails != null) {
      _scopeGuard = Timer.periodic(const Duration(milliseconds: 400), (_) {
        if (!mounted || _retired || widget.isCurrent()) return;
        setState(() {
          _retired = true;
          _hostDetails = null;
          _detailsError = 'Host or folder changed. Reopen details.';
        });
        _scopeGuard?.cancel();
      });
    }
    final cached = widget.thumbnail;
    if (cached != null) {
      cached.then((result) {
        if (mounted &&
            widget.isCurrent() &&
            !_loading &&
            _preview == null &&
            result != null) {
          setState(() => _preview = result);
        }
      });
    }
  }

  @override
  void dispose() {
    _scopeGuard?.cancel();
    super.dispose();
  }

  Future<void> _loadDetails() async {
    final load = widget.loadHostDetails;
    if (load == null || !_current || _detailsBusy) return;
    setState(() {
      _detailsBusy = true;
      _hostDetails = null;
      _detailsError = null;
    });
    try {
      final details = await load(_entry.isDirectory);
      if (!mounted || !_current) return;
      if (details.relativePath != _entry.relativePath ||
          details.isDirectory != _entry.isDirectory ||
          details.includeHidden != widget.includeHidden ||
          (_entry.isDirectory != (details.contents != null))) {
        throw const FormatException('Entry metadata differs');
      }
      setState(() => _hostDetails = details);
    } on Object {
      if (mounted && _current) {
        setState(
          () => _detailsError = 'Host details unavailable. The entry may have changed or crossed a workspace boundary.',
        );
      }
    } finally {
      if (mounted) setState(() => _detailsBusy = false);
    }
  }

  String _limitReason(String limit) => switch (limit) {
    'entryLimit' => '10,000-entry scan limit reached',
    'depthLimit' => '32-level folder depth limit reached',
    'timeLimit' => 'Scan time limit reached',
    'sizeLimit' => 'Supported byte count limit reached',
    _ => 'Scan limit reached',
  };

  Future<void> _loadPreview() async {
    if (_loading || !_canPreview || !widget.isCurrent()) return;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final remote = widget.hostPreview;
      final media = widget.hostMediaPreview;
      final preview = _canMediaPreview && media != null
          ? await loadHostWorkspaceMediaThumbnail(
              _entry,
              media,
              isCurrent: () => mounted && widget.isCurrent(),
              maxEdge: _mediaEdge,
            )
          : remote != null
          ? await loadHostWorkspaceThumbnail(
              _entry,
              remote,
              isCurrent: () => mounted && widget.isCurrent(),
              maxEdge: 768,
            )
          : await loadWorkspaceThumbnail(
              _entry,
              widget.read,
              isCurrent: () => mounted && widget.isCurrent(),
              maxBytes: maxMobileWorkspaceImagePreviewBytes,
              maxEdge: 768,
            );
      if (mounted && widget.isCurrent()) setState(() => _preview = preview);
    } on Object {
      if (mounted) {
        setState(
          () => _error = 'Preview unavailable. The file may have changed or exceeded preview limits.',
        );
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Widget _detail(String label, String value) => Padding(
    padding: const EdgeInsets.symmetric(vertical: 5),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(label, style: Theme.of(context).textTheme.labelMedium),
        SelectableText(value),
      ],
    ),
  );

  String _size(int bytes) {
    if (bytes < 1024) return '$bytes bytes';
    if (bytes < 1024 * 1024) {
      return '${(bytes / 1024).toStringAsFixed(1)} KiB ($bytes bytes)';
    }
    if (bytes < 1024 * 1024 * 1024) {
      return '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MiB ($bytes bytes)';
    }
    return '${(bytes / (1024 * 1024 * 1024)).toStringAsFixed(2)} GiB ($bytes bytes)';
  }

  @override
  Widget build(BuildContext context) {
    final preview = widget.isCurrent() ? _preview : null;
    final hostDetails = _current ? _hostDetails : null;
    final contents = hostDetails?.contents;
    final mediaInfo = preview?.media;
    final localizations = MaterialLocalizations.of(context);
    final timestamp = hostDetails == null
        ? _entry.modifiedAtMs
        : hostDetails.modifiedAtMs;
    final modified =
        timestamp == null || timestamp < 0 || timestamp > 8640000000000000
        ? null
        : DateTime.fromMillisecondsSinceEpoch(timestamp);
    final dot = _entry.name.lastIndexOf('.');
    final media = _mediaFormat;
    final extension =
        !_entry.isDirectory && dot > 0 && dot < _entry.name.length - 1
        ? _entry.name.substring(dot + 1).toLowerCase()
        : '';
    return AlertDialog(
      title: Text(_entry.isDirectory ? 'Folder details' : 'File details'),
      scrollable: true,
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _detail('Name', _entry.name),
          _detail('Relative path', _entry.relativePath),
          _detail(
            'Type',
            _entry.isDirectory
                ? 'Folder'
                : (extension.isEmpty
                      ? 'File'
                      : '${extension.toUpperCase()} file'),
          ),
          if (hostDetails != null)
            _detail('Full Host path', hostDetails.absolutePath),
          _detail(
            'Size',
            _entry.isDirectory
                ? (contents == null
                      ? 'Folder size not calculated'
                      : '${contents.complete ? '' : 'At least '}${_size(contents.totalBytes)}')
                : _size(hostDetails?.fileSizeBytes ?? _entry.sizeBytes),
          ),
          if (contents != null) ...[
            _detail(
              'Eligible files',
              '${contents.complete ? '' : 'At least '}${contents.files}',
            ),
            _detail(
              'Eligible subfolders',
              '${contents.complete ? '' : 'At least '}${contents.folders}',
            ),
            _detail(
              'Excluded entries',
              '${contents.excludedEntries} (may include whole subtrees)',
            ),
            if (!contents.complete)
              Text(
                'Partial result · ${_limitReason(contents.limit!)}',
                key: const ValueKey('folder-details-partial'),
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            Text(
              widget.includeHidden
                  ? 'Includes eligible hidden names. Protected metadata, links and nested Git roots are excluded.'
                  : 'Excludes hidden names, protected metadata, links and nested Git roots.',
            ),
            const Text(
              'Logical file sizes, not disk allocation. Contents can change during calculation.',
            ),
          ],
          if (widget.loadHostDetails != null) ...[
            OutlinedButton.icon(
              key: const ValueKey('file-details-host-metadata'),
              onPressed: _detailsBusy || !_current ? null : _loadDetails,
              icon: Icon(
                _entry.isDirectory
                    ? Icons.calculate_outlined
                    : Icons.info_outline,
              ),
              label: Text(
                _entry.isDirectory
                    ? (contents == null
                          ? 'Calculate folder size'
                          : 'Recalculate folder size')
                    : (hostDetails == null
                          ? 'Load Host properties'
                          : 'Refresh Host properties'),
              ),
            ),
            if (_detailsBusy) const LinearProgressIndicator(),
            if (_detailsError != null)
              Text(
                _detailsError!,
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            OutlinedButton.icon(
              key: const ValueKey('file-details-copy-full-path'),
              onPressed: !_current || _detailsBusy
                  ? null
                  : () =>
                        Navigator.of(context)
                            .pop(WorkspaceFileDetailsAction.copyAbsolutePath),
              icon: const Icon(Icons.copy_outlined),
              label: const Text('Copy full Host path'),
            ),
          ],
          if (media != null) ...[
            _detail('Media type', media.mimeType),
            if (_entry.sizeBytes > maxWorkspaceMediaStreamBytes)
              const Text('In-app media streaming is limited to 1 GiB.')
            else if (_entry.sizeBytes > maxWorkspaceMediaPreviewBytes)
              const Text('This media uses on-demand streaming.'),
            if (mediaInfo != null) ...[
              if (mediaInfo.durationMs case final duration?)
                _detail('Duration', formatWorkspaceMediaDuration(duration)),
              if (mediaInfo.width != null && mediaInfo.height != null)
                _detail(
                  'Video dimensions',
                  '${mediaInfo.width} × ${mediaInfo.height} px',
                ),
              if (mediaInfo.videoCodec case final codec?)
                _detail('Video codec', codec),
              if (mediaInfo.audioCodec case final codec?)
                _detail('Audio codec', codec),
              if (mediaInfo.sampleRate case final rate?)
                _detail('Sample rate', '$rate Hz'),
              if (mediaInfo.channels case final channels?)
                _detail('Audio channels', '$channels'),
              if (mediaInfo.isVideo && !preview!.hasImage)
                const Text(
                  'Video frame unavailable; media information is still available.',
                ),
            ] else if (!_canMediaPreview)
              const Text(
                'Host media inspection unavailable. Playback may still be supported.',
              ),
          ],
          _detail(
            'Modified',
            modified == null
                ? 'Unavailable on this Host'
                : '${localizations.formatFullDate(modified)} ${localizations.formatTimeOfDay(TimeOfDay.fromDateTime(modified))}',
          ),
          if (preview != null && preview.hasImage) ...[
            const Divider(),
            ClipRRect(
              borderRadius: BorderRadius.circular(8),
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 280),
                child: Image.memory(
                  preview.bytes,
                  fit: BoxFit.contain,
                  key: ValueKey(
                    preview.media == null
                        ? 'file-details-image'
                        : 'file-details-video',
                  ),
                  errorBuilder: (_, _, _) =>
                      const Icon(Icons.broken_image_outlined),
                ),
              ),
            ),
            if (preview.media == null) ...[
              _detail(
                'Image dimensions',
                '${preview.width} × ${preview.height} px',
              ),
              _detail('Media type', preview.mimeType),
            ],
          ],
          if (_isImage && !_canImagePreview)
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: Text(
                widget.hostPreview == null
                    ? 'Quick image preview supports files up to 4 MiB. Update the Host for large images.'
                    : 'Host image preview supports files up to 32 MiB.',
              ),
            ),
          if (_canPreview)
            OutlinedButton.icon(
              key: const ValueKey('file-details-preview'),
              onPressed: _loading || !widget.isCurrent() ? null : _loadPreview,
              icon: Icon(
                media == null
                    ? Icons.image_outlined
                    : media.video
                    ? Icons.movie_outlined
                    : Icons.info_outline,
              ),
              label: Text(
                media == null
                    ? (preview == null
                          ? 'Quick image preview'
                          : 'Load larger preview')
                    : media.video
                    ? (preview == null
                          ? 'Load video preview'
                          : 'Load larger video preview')
                    : 'Load media information',
              ),
            ),
          if (_loading) const LinearProgressIndicator(),
          if (widget.canExport)
            OutlinedButton.icon(
              onPressed: widget.isCurrent() && !_loading
                  ? () =>
                        Navigator.of(context)
                            .pop(WorkspaceFileDetailsAction.exportFile)
                  : null,
              icon: const Icon(Icons.download),
              label: Text(
                _entry.isDirectory
                    ? 'Export folder as ZIP'
                    : 'Download / export file',
              ),
            ),
          if (_error != null)
            Text(
              _error!,
              style: TextStyle(color: Theme.of(context).colorScheme.error),
            ),
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Close'),
        ),
        TextButton(
          onPressed: !widget.isCurrent()
              ? null
              : () =>
                    Navigator.of(context)
                        .pop(WorkspaceFileDetailsAction.copyPath),
          child: const Text('Copy path'),
        ),
        FilledButton(
          onPressed: !widget.isCurrent()
              ? null
              : () =>
                    Navigator.of(context).pop(WorkspaceFileDetailsAction.open),
          child: Text(
            _entry.isDirectory
                ? 'Open folder'
                : media != null
                ? 'Open media'
                : 'Open file',
          ),
        ),
      ],
    );
  }
}
