import 'dart:async';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_file_export.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:path_provider/path_provider.dart';
import 'package:share_plus/share_plus.dart';

import 'dart:io';

enum WorkspaceFileHandoffAction { save, share, open }

enum WorkspaceFileHandoffResult {
  saved,
  shared,
  presented,
  cancelled,
  unavailable,
}

typedef WorkspaceFileHandoff = Future<WorkspaceFileHandoffResult> Function(
  WorkspaceFileExport file,
  WorkspaceFileHandoffAction action,
  Rect? origin,
);

bool get supportsWorkspaceFileHandoff =>
    !kIsWeb &&
    (defaultTargetPlatform == TargetPlatform.android ||
        defaultTargetPlatform == TargetPlatform.iOS);

const _channel = MethodChannel('dev.leynier.alera/workspace_file_handoff');

Future<WorkspaceFileHandoffResult> handoffWorkspaceFile(
  WorkspaceFileExport file,
  WorkspaceFileHandoffAction action,
  Rect? origin,
) async {
  if (action == WorkspaceFileHandoffAction.share) {
    final result = await SharePlus.instance.share(
      ShareParams(
        files: [XFile(file.file.path, mimeType: file.mimeType)],
        sharePositionOrigin: origin,
      ),
    );
    return switch (result.status) {
      ShareResultStatus.success => WorkspaceFileHandoffResult.shared,
      ShareResultStatus.dismissed => WorkspaceFileHandoffResult.cancelled,
      ShareResultStatus.unavailable => WorkspaceFileHandoffResult.presented,
    };
  }
  final value = await _channel.invokeMethod<String>(action.name, {
    'path': file.file.path,
    'mime': file.mimeType,
  });
  return switch (value) {
    'saved' => WorkspaceFileHandoffResult.saved,
    'presented' => WorkspaceFileHandoffResult.presented,
    'cancelled' => WorkspaceFileHandoffResult.cancelled,
    'unavailable' => WorkspaceFileHandoffResult.unavailable,
    _ => throw const FormatException('Invalid system file action result.'),
  };
}

/// Explicit download, followed by an explicit system action. The native
/// picker is never presented for partial or connection-invalidated data.
class WorkspaceFileExportScreen extends ConsumerStatefulWidget {
  const WorkspaceFileExportScreen({
    super.key,
    required this.hostId,
    required this.entry,
    required this.read,
    required this.isCurrent,
    this.temporaryDirectory,
    this.handoff = handoffWorkspaceFile,
  });

  final String hostId;
  final MobileWorkspaceDirectoryEntry entry;
  final WorkspaceExportRead read;
  final bool Function() isCurrent;
  final Future<Directory> Function()? temporaryDirectory;
  final WorkspaceFileHandoff handoff;

  @override
  ConsumerState<WorkspaceFileExportScreen> createState() =>
      _WorkspaceFileExportScreenState();
}

class _WorkspaceFileExportScreenState
    extends ConsumerState<WorkspaceFileExportScreen> {
  WorkspaceFileExport? _ready;
  Timer? _guard;
  bool _loading = false;
  bool _handingOff = false;
  bool _closing = false;
  bool _invalidated = false;
  int _epoch = 0;
  int _received = 0;
  String? _notice;

  bool get _current =>
      mounted && !_closing && !_invalidated && widget.isCurrent();

  @override
  void initState() {
    super.initState();
    _guard = Timer.periodic(const Duration(milliseconds: 400), (_) {
      if (!_current) _invalidate();
    });
  }

  Future<void> _cleanup(WorkspaceFileExport? file) async {
    try {
      await file?.dispose();
    } on FileSystemException {
      // The app-private cache will be pruned on a later export.
    }
  }

  void _invalidate() {
    if (!mounted || _closing || _invalidated) return;
    _guard?.cancel();
    setState(() {
      _invalidated = true;
      _epoch++;
      _notice = 'Connection or folder changed. Reopen the file to export.';
      if (!_handingOff) {
        final file = _ready;
        _ready = null;
        unawaited(_cleanup(file));
      }
    });
  }

  @override
  void dispose() {
    _closing = true;
    _epoch++;
    _guard?.cancel();
    final file = _ready;
    _ready = null;
    // A picker that was already authorized owns its retained source until
    // completion. The asynchronous handoff's finally block releases it.
    if (!_handingOff) unawaited(_cleanup(file));
    super.dispose();
  }

  Future<void> _download() async {
    if (!_current ||
        _loading ||
        _handingOff ||
        _ready != null ||
        !supportsWorkspaceFileHandoff ||
        !canExportWorkspaceEntry(widget.entry)) {
      return;
    }
    final epoch = ++_epoch;
    bool current() => _current && _epoch == epoch;
    setState(() {
      _loading = true;
      _received = 0;
      _notice = null;
    });
    WorkspaceFileExport? result;
    try {
      final root = await (widget.temporaryDirectory ?? getTemporaryDirectory)();
      if (!current()) return;
      result = await downloadWorkspaceFileExport(
        entry: widget.entry,
        temporaryRoot: root,
        read: widget.read,
        isCurrent: current,
        onProgress: (bytes, _) {
          if (current()) setState(() => _received = bytes);
        },
      );
      if (!current()) return;
      setState(() {
        _ready = result;
        _notice = 'Download complete. Choose what to do with the local copy.';
      });
      result = null;
    } on WorkspaceExportCancelled {
      // Cancel and invalidation already set their distinct notices.
    } on WorkspaceExportCacheFull {
      if (current()) {
        setState(
          () => _notice = 'Temporary export cache is full. Try again after older exports expire.',
        );
      }
    } on Object {
      if (current()) {
        setState(
          () => _notice = 'Could not download the complete file. No partial export is available.',
        );
      }
    } finally {
      await _cleanup(result);
      if (mounted && !_closing) setState(() => _loading = false);
    }
  }

  void _cancel() {
    if (!_loading) return;
    setState(() {
      _epoch++;
      _notice = 'Download cancelled.';
    });
  }

  Future<void> _handoff(
    WorkspaceFileHandoffAction action,
    BuildContext buttonContext,
  ) async {
    final file = _ready;
    if (file == null || !_current || _loading || _handingOff) return;
    final render = buttonContext.findRenderObject();
    final origin = render is RenderBox && render.hasSize
        ? render.localToGlobal(Offset.zero) & render.size
        : null;
    setState(() {
      _handingOff = true;
      _notice = null;
    });
    try {
      // Retain before invoking the system: it may consume the file later.
      await file.retainForHandoff();
      if (!_current || !identical(file, _ready)) return;
      final outcome = await widget.handoff(file, action, origin);
      if (_current) {
        setState(
          () => _notice = switch (outcome) {
            WorkspaceFileHandoffResult.saved =>
              'Saved to the selected location.',
            WorkspaceFileHandoffResult.shared =>
              'System share action completed.',
            WorkspaceFileHandoffResult.presented =>
              'System file action opened.',
            WorkspaceFileHandoffResult.cancelled =>
              'System file action cancelled.',
            WorkspaceFileHandoffResult.unavailable =>
              'No compatible system file action is available.',
          },
        );
      }
    } on PlatformException catch (error) {
      if (_current) {
        setState(
          () => _notice = error.code == 'save_incomplete'
              ? 'Save failed. The selected destination may contain a partial file.'
              : 'Could not open the system file action. Try again.',
        );
      }
    } on Object {
      if (_current) {
        setState(
          () => _notice = 'Could not open the system file action. Try again.',
        );
      }
    } finally {
      if (!_current) {
        _ready = null;
        await _cleanup(file);
      }
      if (mounted && !_closing) setState(() => _handingOff = false);
    }
  }

  String _size(int bytes) => bytes < 1024
      ? '$bytes B'
      : bytes < 1024 * 1024
      ? '${(bytes / 1024).toStringAsFixed(1)} KiB'
      : '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MiB';

  Widget _action(
    WorkspaceFileHandoffAction action,
    String label,
    IconData icon, {
    bool primary = false,
  }) {
    return Builder(
      builder: (buttonContext) {
        final VoidCallback? callback = _current && !_handingOff
            ? () => unawaited(_handoff(action, buttonContext))
            : null;
        return primary
            ? FilledButton.icon(
                onPressed: callback,
                icon: Icon(icon),
                label: Text(label),
              )
            : OutlinedButton.icon(
                onPressed: callback,
                icon: Icon(icon),
                label: Text(label),
              );
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    ref.listen(hostConnectionControllerProvider(widget.hostId), (_, _) {
      if (!_current) _invalidate();
    });
    final total = widget.entry.sizeBytes;
    final ready = _current ? _ready : null;
    return PopScope(
      // Back/swipe during download retires the route immediately. Any
      // already-issued Host read is fenced before the next chunk or publish.
      canPop: !_handingOff,
      child: Scaffold(
        appBar: AppBar(title: const Text('Download / export file')),
        body: SafeArea(
          child: ListView(
            padding: const EdgeInsets.all(16),
            children: [
              const Icon(Icons.file_download_outlined, size: 52),
              const SizedBox(height: 12),
              Text(
                widget.entry.name,
                style: Theme.of(context).textTheme.titleLarge,
                textAlign: TextAlign.center,
              ),
              const SizedBox(height: 8),
              SelectableText(
                widget.entry.relativePath,
                textAlign: TextAlign.center,
              ),
              Text(_size(total), textAlign: TextAlign.center),
              const SizedBox(height: 20),
              if (!_current)
                const Text(
                  'Connection or folder changed. Reopen the file to export.',
                )
              else if (!supportsWorkspaceFileHandoff)
                const Text('Local file export is available on Android and iOS.')
              else if (!canExportWorkspaceEntry(widget.entry))
                const Text(
                  'File export requires a safe filename and a file up to 256 MiB.',
                )
              else if (_loading) ...[
                LinearProgressIndicator(
                  value: total == 0 ? null : _received / total,
                ),
                const SizedBox(height: 8),
                Text('${_size(_received)} / ${_size(total)}'),
                TextButton(
                  onPressed: _cancel,
                  child: const Text('Cancel download'),
                ),
              ] else if (ready == null) ...[
                const Text(
                  'Download the original file, not its preview. Nothing is sent to another app until you choose an action.',
                ),
                const SizedBox(height: 12),
                FilledButton.icon(
                  key: const ValueKey('workspace-export-download'),
                  onPressed: _download,
                  icon: const Icon(Icons.download),
                  label: const Text('Download file'),
                ),
              ] else ...[
                Text(ready.mimeType),
                const SizedBox(height: 8),
                _action(
                  WorkspaceFileHandoffAction.save,
                  'Save to device',
                  Icons.save_alt,
                  primary: true,
                ),
                _action(
                  WorkspaceFileHandoffAction.share,
                  'Share file',
                  Icons.share_outlined,
                ),
                _action(
                  WorkspaceFileHandoffAction.open,
                  'Open in another app',
                  Icons.open_in_new,
                ),
                const SizedBox(height: 8),
                const Text(
                  'The system receives a local copy. Editing it does not change the Host file.',
                ),
              ],
              if (_handingOff) const LinearProgressIndicator(),
              if (_notice != null && !_invalidated)
                Padding(
                  padding: const EdgeInsets.only(top: 12),
                  child: Text(_notice!),
                ),
            ],
          ),
        ),
      ),
    );
  }
}
