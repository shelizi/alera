import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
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
    'entryLimit' => mobileText(context, '10,000-entry scan limit reached'),
    'depthLimit' => mobileText(context, '32-level folder depth limit reached'),
    'timeLimit' => mobileText(context, 'Scan time limit reached'),
    'sizeLimit' => mobileText(context, 'Supported byte count limit reached'),
    _ => mobileText(context, 'Scan limit reached'),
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
    final exact = mobileText(context, '{count} bytes', {'count': bytes});
    if (bytes < 1024) return exact;
    if (bytes < 1024 * 1024) {
      return '${(bytes / 1024).toStringAsFixed(1)} KiB ($exact)';
    }
    if (bytes < 1024 * 1024 * 1024) {
      return '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MiB ($exact)';
    }
    return '${(bytes / (1024 * 1024 * 1024)).toStringAsFixed(2)} GiB ($exact)';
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
      title: Text(
        _entry.isDirectory
            ? mobileText(context, 'Folder details')
            : mobileText(context, 'File details'),
      ),
      scrollable: true,
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _detail(mobileText(context, 'Name'), _entry.name),
          _detail(mobileText(context, 'Relative path'), _entry.relativePath),
          _detail(
            mobileText(context, 'Type'),
            _entry.isDirectory
                ? mobileText(context, 'Folder')
                : (extension.isEmpty
                      ? mobileText(context, 'File')
                      : mobileText(context, '{extension} file', {
                          'extension': extension.toUpperCase(),
                        })),
          ),
          if (hostDetails != null)
            _detail(
              mobileText(context, 'Full Host path'),
              hostDetails.absolutePath,
            ),
          _detail(
            mobileText(context, 'Size'),
            _entry.isDirectory
                ? (contents == null
                      ? mobileText(context, 'Folder size not calculated')
                      : contents.complete
                      ? _size(contents.totalBytes)
                      : mobileText(context, 'At least {value}', {
                          'value': _size(contents.totalBytes),
                        }))
                : _size(hostDetails?.fileSizeBytes ?? _entry.sizeBytes),
          ),
          if (contents != null) ...[
            _detail(
              mobileText(context, 'Eligible files'),
              contents.complete
                  ? contents.files.toString()
                  : mobileText(context, 'At least {value}', {
                      'value': contents.files.toString(),
                    }),
            ),
            _detail(
              mobileText(context, 'Eligible subfolders'),
              contents.complete
                  ? contents.folders.toString()
                  : mobileText(context, 'At least {value}', {
                      'value': contents.folders.toString(),
                    }),
            ),
            _detail(
              mobileText(context, 'Excluded entries'),
              mobileText(context, '{count} (may include whole subtrees)', {
                'count': contents.excludedEntries,
              }),
            ),
            if (!contents.complete)
              Text(
                mobileText(context, 'Partial result · {reason}', {
                  'reason': _limitReason(contents.limit!),
                }),
                key: const ValueKey('folder-details-partial'),
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            Text(
              widget.includeHidden
                  ? mobileText(
                      context,
                      'Includes eligible hidden names. Protected metadata, links and nested Git roots are excluded.',
                    )
                  : mobileText(
                      context,
                      'Excludes hidden names, protected metadata, links and nested Git roots.',
                    ),
            ),
            const MobileText(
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
                          ? mobileText(context, 'Calculate folder size')
                          : mobileText(context, 'Recalculate folder size'))
                    : (hostDetails == null
                          ? mobileText(context, 'Load Host properties')
                          : mobileText(context, 'Refresh Host properties')),
              ),
            ),
            if (_detailsBusy) const LinearProgressIndicator(),
            if (_detailsError != null)
              Text(
                mobileText(context, _detailsError!),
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
              label: const MobileText('Copy full Host path'),
            ),
          ],
          if (media != null) ...[
            _detail(mobileText(context, 'Media type'), media.mimeType),
            if (_entry.sizeBytes > maxWorkspaceMediaStreamBytes)
              const MobileText('In-app media streaming is limited to 1 GiB.')
            else if (_entry.sizeBytes > maxWorkspaceMediaPreviewBytes)
              const MobileText('This media uses on-demand streaming.'),
            if (mediaInfo != null) ...[
              if (mediaInfo.durationMs case final duration?)
                _detail(
                  mobileText(context, 'Duration'),
                  formatWorkspaceMediaDuration(duration),
                ),
              if (mediaInfo.width != null && mediaInfo.height != null)
                _detail(
                  mobileText(context, 'Video dimensions'),
                  '${mediaInfo.width} × ${mediaInfo.height} px',
                ),
              if (mediaInfo.videoCodec case final codec?)
                _detail(mobileText(context, 'Video codec'), codec),
              if (mediaInfo.audioCodec case final codec?)
                _detail(mobileText(context, 'Audio codec'), codec),
              if (mediaInfo.sampleRate case final rate?)
                _detail(mobileText(context, 'Sample rate'), '$rate Hz'),
              if (mediaInfo.channels case final channels?)
                _detail(mobileText(context, 'Audio channels'), '$channels'),
              if (mediaInfo.isVideo && !preview!.hasImage)
                const MobileText(
                  'Video frame unavailable; media information is still available.',
                ),
            ] else if (!_canMediaPreview)
              const MobileText(
                'Host media inspection unavailable. Playback may still be supported.',
              ),
          ],
          _detail(
            mobileText(context, 'Modified'),
            modified == null
                ? mobileText(context, 'Unavailable on this Host')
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
                mobileText(context, 'Image dimensions'),
                '${preview.width} × ${preview.height} px',
              ),
              _detail(mobileText(context, 'Media type'), preview.mimeType),
            ],
          ],
          if (_isImage && !_canImagePreview)
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: Text(
                widget.hostPreview == null
                    ? mobileText(
                        context,
                        'Quick image preview supports files up to 4 MiB. Update the Host for large images.',
                      )
                    : mobileText(
                        context,
                        'Host image preview supports files up to 32 MiB.',
                      ),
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
                          ? mobileText(context, 'Quick image preview')
                          : mobileText(context, 'Load larger preview'))
                    : media.video
                    ? (preview == null
                          ? mobileText(context, 'Load video preview')
                          : mobileText(context, 'Load larger video preview'))
                    : mobileText(context, 'Load media information'),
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
                    ? mobileText(context, 'Export folder as ZIP')
                    : mobileText(context, 'Download / export file'),
              ),
            ),
          if (_error != null)
            Text(
              mobileText(context, _error!),
              style: TextStyle(color: Theme.of(context).colorScheme.error),
            ),
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const MobileText('Close'),
        ),
        TextButton(
          onPressed: !widget.isCurrent()
              ? null
              : () =>
                    Navigator.of(context)
                        .pop(WorkspaceFileDetailsAction.copyPath),
          child: const MobileText('Copy path'),
        ),
        FilledButton(
          onPressed: !widget.isCurrent()
              ? null
              : () =>
                    Navigator.of(context).pop(WorkspaceFileDetailsAction.open),
          child: Text(
            _entry.isDirectory
                ? mobileText(context, 'Open folder')
                : media != null
                ? mobileText(context, 'Open media')
                : mobileText(context, 'Open file'),
          ),
        ),
      ],
    );
  }
}
