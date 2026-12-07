import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_image_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_media_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_thumbnail_loader.dart';
import 'package:flutter/material.dart';

enum WorkspaceFileDetailsAction { open, copyPath }

class WorkspaceFileDetailsSheet extends StatefulWidget {
  const WorkspaceFileDetailsSheet({
    super.key,
    required this.entry,
    required this.read,
    required this.isCurrent,
    this.thumbnail,
    this.hostPreview,
  });

  final MobileWorkspaceDirectoryEntry entry;
  final WorkspaceThumbnailRead read;
  final WorkspaceHostImagePreview? hostPreview;
  final bool Function() isCurrent;
  final Future<MobileWorkspaceThumbnail?>? thumbnail;

  @override
  State<WorkspaceFileDetailsSheet> createState() => _WorkspaceFileDetailsSheetState();
}

class _WorkspaceFileDetailsSheetState extends State<WorkspaceFileDetailsSheet> {
  MobileWorkspaceThumbnail? _preview;
  bool _loading = false;
  String? _error;

  MobileWorkspaceDirectoryEntry get _entry => widget.entry;
  bool get _isImage => !_entry.isDirectory && isWorkspaceRasterImage(_entry.relativePath);
  bool get _canPreview => _isImage && _entry.sizeBytes > 0 &&
      _entry.sizeBytes <= (widget.hostPreview == null
          ? maxMobileWorkspaceImagePreviewBytes : maxHostImagePreviewSourceBytes);

  @override
  void initState() {
    super.initState();
    final cached = widget.thumbnail;
    if (cached != null) {
      cached.then((result) {
        if (mounted && widget.isCurrent() && !_loading && _preview == null && result != null) {
          setState(() => _preview = result);
        }
      });
    }
  }

  Future<void> _loadPreview() async {
    if (_loading || !_canPreview || !widget.isCurrent()) return;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final remote = widget.hostPreview;
      final preview = remote != null
          ? await loadHostWorkspaceThumbnail(_entry, remote,
              isCurrent: () => mounted && widget.isCurrent(), maxEdge: 768)
          : await loadWorkspaceThumbnail(_entry, widget.read,
              isCurrent: () => mounted && widget.isCurrent(),
              maxBytes: maxMobileWorkspaceImagePreviewBytes, maxEdge: 768);
      if (mounted && widget.isCurrent()) setState(() => _preview = preview);
    } on Object {
      if (mounted) {
        setState(() => _error = 'Preview unavailable. The file may have changed or exceeded the image limits.');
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
    if (bytes < 1024 * 1024) return '${(bytes / 1024).toStringAsFixed(1)} KiB ($bytes bytes)';
    if (bytes < 1024 * 1024 * 1024) return '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MiB ($bytes bytes)';
    return '${(bytes / (1024 * 1024 * 1024)).toStringAsFixed(2)} GiB ($bytes bytes)';
  }

  @override
  Widget build(BuildContext context) {
    final preview = _preview;
    final localizations = MaterialLocalizations.of(context);
    final timestamp = _entry.modifiedAtMs;
    final modified = timestamp == null || timestamp < 0 || timestamp > 8640000000000000
        ? null : DateTime.fromMillisecondsSinceEpoch(timestamp);
    final dot = _entry.name.lastIndexOf('.');
    final media = _entry.isDirectory ? null : WorkspaceMediaFormat.forPath(_entry.relativePath);
    final extension = !_entry.isDirectory && dot > 0 && dot < _entry.name.length - 1
        ? _entry.name.substring(dot + 1).toLowerCase() : '';
    return AlertDialog(
      title: Text(_entry.isDirectory ? 'Folder details' : 'File details'),
      scrollable: true,
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _detail('Name', _entry.name),
          _detail('Relative path', _entry.relativePath),
          _detail('Type', _entry.isDirectory ? 'Folder' : (extension.isEmpty ? 'File' : '${extension.toUpperCase()} file')),
          _detail('Size', _entry.isDirectory ? 'Folder size not calculated' : _size(_entry.sizeBytes)),
          if (media != null) ...[
            _detail('Media type', media.mimeType),
            if (_entry.sizeBytes > maxWorkspaceMediaStreamBytes)
              const Text('In-app media streaming is limited to 1 GiB.')
            else if (_entry.sizeBytes > maxWorkspaceMediaPreviewBytes)
              const Text('This media uses on-demand streaming.'),
          ],
          _detail('Modified', modified == null ? 'Unavailable on this Host' :
              '${localizations.formatFullDate(modified)} ${localizations.formatTimeOfDay(TimeOfDay.fromDateTime(modified))}'),
          if (preview != null && widget.isCurrent()) ...[
            const Divider(),
            ClipRRect(
              borderRadius: BorderRadius.circular(8),
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 280),
                child: Image.memory(
                  preview.bytes, fit: BoxFit.contain,
                  key: const ValueKey('file-details-image'),
                  errorBuilder: (_, _, _) => const Icon(Icons.broken_image_outlined),
                ),
              ),
            ),
            _detail('Image dimensions', '${preview.width} × ${preview.height} px'),
            _detail('Media type', preview.mimeType),
          ],
          if (_isImage && !_canPreview)
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: Text(widget.hostPreview == null
                  ? 'Quick image preview supports files up to 4 MiB. Update the Host for large images.'
                  : 'Host image preview supports files up to 32 MiB.'),
            ),
          if (_canPreview)
            OutlinedButton.icon(
              key: const ValueKey('file-details-preview'),
              onPressed: _loading || !widget.isCurrent() ? null : _loadPreview,
              icon: const Icon(Icons.image_outlined),
              label: Text(preview == null ? 'Quick image preview' : 'Load larger preview'),
            ),
          if (_loading) const LinearProgressIndicator(),
          if (_error != null) Text(_error!, style: TextStyle(color: Theme.of(context).colorScheme.error)),
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Close'),
        ),
        TextButton(
          onPressed: !widget.isCurrent() ? null : () => Navigator.of(context).pop(WorkspaceFileDetailsAction.copyPath),
          child: const Text('Copy path'),
        ),
        FilledButton(
          onPressed: !widget.isCurrent() ? null : () => Navigator.of(context).pop(WorkspaceFileDetailsAction.open),
          child: Text(_entry.isDirectory ? 'Open folder' : media != null ? 'Open media' : 'Open file'),
        ),
      ],
    );
  }
}
