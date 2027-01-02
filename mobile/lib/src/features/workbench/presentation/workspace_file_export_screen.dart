import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_file_export.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_file_size_label.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_current_scope_guard.dart';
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
    required MobileWorkspaceDirectoryEntry this.entry,
    required this.read,
    required this.isCurrent,
    this.temporaryDirectory,
    this.handoff = handoffWorkspaceFile,
  }) : zipSelection = null,
       list = null;

  const WorkspaceFileExportScreen.zip({
    super.key,
    required this.hostId,
    required WorkspaceZipSelection selection,
    required WorkspaceExportList this.list,
    required this.read,
    required this.isCurrent,
    this.temporaryDirectory,
    this.handoff = handoffWorkspaceFile,
  }) : entry = null,
       zipSelection = selection;

  final String hostId;
  final MobileWorkspaceDirectoryEntry? entry;
  final WorkspaceZipSelection? zipSelection;
  final WorkspaceExportList? list;
  final WorkspaceExportRead read;
  final bool Function() isCurrent;
  final Future<Directory> Function()? temporaryDirectory;
  final WorkspaceFileHandoff handoff;

  @override
  ConsumerState<WorkspaceFileExportScreen> createState() =>
      _WorkspaceFileExportScreenState();
}

class _WorkspaceFileExportScreenState
    extends ConsumerState<WorkspaceFileExportScreen>
    with MobileCurrentScopeGuard<WorkspaceFileExportScreen> {
  WorkspaceFileExport? _ready;
  bool _loading = false;
  bool _handingOff = false;
  bool _closing = false;
  bool _invalidated = false;
  int _epoch = 0;
  int _received = 0;
  WorkspaceZipPlan? _zipPlan;
  bool _reviewing = false;
  int _reviewEntries = 0;
  int _completedEntries = 0;
  String? _archiveEntry;
  String? _notice;

  bool get _isZip => widget.zipSelection != null;
  bool get _eligible => _isZip || canExportWorkspaceEntry(widget.entry!);
  int get _total =>
      _isZip ? _zipPlan?.totalBytes ?? 0 : widget.entry!.sizeBytes;
  bool get _current =>
      mounted && !_closing && !_invalidated && widget.isCurrent();

  @override
  void initState() {
    super.initState();
    watchCurrentScope(
      isCurrent: () => widget.isCurrent(),
      onScopeLost: _invalidate,
    );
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
    stopWatchingCurrentScope();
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
    final file = _ready;
    _ready = null;
    // A picker that was already authorized owns its retained source until
    // completion. The asynchronous handoff's finally block releases it.
    if (!_handingOff) unawaited(_cleanup(file));
    super.dispose();
  }

  Future<void> _reviewZip() async {
    final selection = widget.zipSelection;
    if (selection == null ||
        !_current ||
        _loading ||
        _handingOff ||
        _ready != null ||
        !supportsWorkspaceFileHandoff) {
      return;
    }
    final epoch = ++_epoch;
    bool current() => _current && _epoch == epoch;
    setState(() {
      _loading = true;
      _reviewing = true;
      _zipPlan = null;
      _reviewEntries = 0;
      _notice = null;
    });
    try {
      final plan = await reviewWorkspaceZip(
        selection: selection,
        list: widget.list!,
        isCurrent: current,
        onProgress: (entries) {
          if (current()) setState(() => _reviewEntries = entries);
        },
      );
      if (current()) setState(() => _zipPlan = plan);
    } on WorkspaceZipLimit {
      if (current()) {
        setState(
          () => _notice = 'ZIP review exceeds the size, entry, depth or time limit. Select fewer items.',
        );
      }
    } on WorkspaceZipChanged {
      if (current()) {
        setState(
          () => _notice = 'Selected items changed. Return to Explorer and refresh the folder.',
        );
      }
    } on Object {
      if (current()) {
        setState(
          () => _notice = 'Could not review the complete eligible selection. Nothing was downloaded.',
        );
      }
    } finally {
      if (mounted && !_closing) {
        setState(() {
          _loading = false;
          _reviewing = false;
        });
      }
    }
  }

  Future<void> _download() async {
    if (!_current ||
        _loading ||
        _handingOff ||
        _ready != null ||
        !supportsWorkspaceFileHandoff ||
        !_eligible ||
        (_isZip && _zipPlan == null)) {
      return;
    }
    final epoch = ++_epoch;
    bool current() => _current && _epoch == epoch;
    setState(() {
      _loading = true;
      _received = 0;
      _completedEntries = 0;
      _archiveEntry = null;
      _notice = null;
    });
    WorkspaceFileExport? result;
    try {
      final root = await (widget.temporaryDirectory ?? getTemporaryDirectory)();
      if (!current()) return;
      void progress(int bytes, int total) {
        if (current()) setState(() => _received = bytes);
      }

      final plan = _zipPlan;
      result = plan == null
          ? await downloadWorkspaceFileExport(
              entry: widget.entry!,
              temporaryRoot: root,
              read: widget.read,
              isCurrent: current,
              onProgress: progress,
            )
          : await downloadWorkspaceZip(
              plan: plan,
              temporaryRoot: root,
              list: widget.list!,
              read: widget.read,
              isCurrent: current,
              onProgress: progress,
              onEntry: (path, complete, count) {
                if (current()) {
                  setState(() {
                    _archiveEntry = path;
                    _completedEntries = complete;
                  });
                }
              },
            );
      if (!current()) return;
      setState(() {
        _ready = result;
        _notice = _isZip
            ? 'ZIP complete. Choose what to do with the local archive.'
            : 'Download complete. Choose what to do with the local copy.';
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
    } on WorkspaceZipChanged {
      if (current()) {
        setState(() {
          _zipPlan = null;
          _notice =
              'Archive contents changed. Review again before downloading.';
        });
      }
    } on WorkspaceZipLimit {
      if (current()) {
        setState(() {
          _zipPlan = null;
          _notice = 'Archive review exceeds the limits. Select fewer items.';
        });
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
      _notice = _reviewing ? 'Review cancelled.' : 'Download cancelled.';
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

  Future<void> _showZipContents(WorkspaceZipPlan plan) async {
    if (!_current || _loading || _handingOff) return;
    await showModalBottomSheet<void>(
      context: context,
      useSafeArea: true,
      isScrollControlled: true,
      showDragHandle: true,
      builder: (sheet) => SizedBox(
        height: MediaQuery.sizeOf(sheet).height * .7,
        child: Column(
          children: [
            ListTile(
              title: Text(
                mobileText(sheet, 'ZIP contents · {count} entries', {
                  'count': plan.items.length,
                }),
              ),
            ),
            const Divider(height: 1),
            Expanded(
              child: ListView.builder(
                itemCount: plan.items.length,
                itemBuilder: (_, index) {
                  final item = plan.items[index];
                  return ListTile(
                    dense: true,
                    leading: Icon(
                      item.entry.isDirectory
                          ? Icons.folder_outlined
                          : Icons.description_outlined,
                    ),
                    title: Text(item.archivePath),
                    subtitle: item.entry.isDirectory
                        ? null
                        : Text(mobileBinarySizeLabel(item.entry.sizeBytes)),
                  );
                },
              ),
            ),
          ],
        ),
      ),
    );
  }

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
    final total = _total;
    final plan = _zipPlan;
    final selection = widget.zipSelection;
    final ready = _current ? _ready : null;
    return PopScope(
      // Back/swipe during download retires the route immediately. Any
      // already-issued Host read is fenced before the next chunk or publish.
      canPop: !_handingOff,
      child: Scaffold(
        appBar: AppBar(
          title: Text(
            _isZip
                ? mobileText(context, 'Export ZIP')
                : mobileText(context, 'Download / export file'),
          ),
        ),
        body: SafeArea(
          child: ListView(
            padding: const EdgeInsets.all(16),
            children: [
              Icon(
                _isZip
                    ? Icons.folder_zip_outlined
                    : Icons.file_download_outlined,
                size: 52,
              ),
              const SizedBox(height: 12),
              Text(
                selection?.fileName ?? widget.entry!.name,
                style: Theme.of(context).textTheme.titleLarge,
                textAlign: TextAlign.center,
              ),
              const SizedBox(height: 8),
              SelectableText(
                selection == null
                    ? widget.entry!.relativePath
                    : mobileText(context, '{count} selected · /{path}', {
                        'count': selection.roots.length,
                        'path': selection.directory,
                      }),
                textAlign: TextAlign.center,
              ),
              if (!_isZip || plan != null)
                Text(mobileBinarySizeLabel(total), textAlign: TextAlign.center),
              const SizedBox(height: 20),
              if (!_current)
                const MobileText(
                  'Connection or folder changed. Reopen the file to export.',
                )
              else if (!supportsWorkspaceFileHandoff)
                const MobileText(
                  'Local file export is available on Android and iOS.',
                )
              else if (!_eligible)
                const MobileText(
                  'File export requires a safe filename and a file up to 256 MiB.',
                )
              else if (_loading) ...[
                LinearProgressIndicator(
                  value:
                      _reviewing ||
                          total == 0 ||
                          (_isZip && _archiveEntry == '')
                      ? null
                      : _received / total,
                ),
                const SizedBox(height: 8),
                if (_reviewing)
                  Text(
                    mobileText(
                      context,
                      'Reviewing ZIP contents · {count} entries',
                      {'count': _reviewEntries},
                    ),
                  )
                else ...[
                  Text(
                    '${mobileBinarySizeLabel(_received)} / ${mobileBinarySizeLabel(total)}',
                  ),
                  if (_isZip)
                    Text(
                      _archiveEntry == null ||
                              _archiveEntry == '' ||
                              plan == null
                          ? mobileText(context, 'Checking archive scope…')
                          : '$_completedEntries / ${plan.items.length} · $_archiveEntry',
                      maxLines: 3,
                      overflow: TextOverflow.ellipsis,
                    ),
                ],
                TextButton(
                  onPressed: _cancel,
                  child: Text(
                    _reviewing
                        ? mobileText(context, 'Cancel review')
                        : mobileText(context, 'Cancel download'),
                  ),
                ),
              ] else if (_isZip && plan == null) ...[
                Text(
                  selection!.roots.map((entry) => entry.name).join(', '),
                  maxLines: 5,
                  overflow: TextOverflow.ellipsis,
                ),
                const SizedBox(height: 8),
                Text(
                  selection.showHidden
                      ? mobileText(context, 'Includes eligible hidden entries.')
                      : mobileText(context, 'Hidden entries are excluded.'),
                ),
                const MobileText(
                  'Only eligible regular files and folders are included. Protected paths and symlinks are excluded by the Host.',
                ),
                const SizedBox(height: 12),
                FilledButton.icon(
                  key: const ValueKey('workspace-zip-review'),
                  onPressed: _reviewZip,
                  icon: const Icon(Icons.checklist),
                  label: const MobileText('Review ZIP contents'),
                ),
              ] else if (_isZip && ready == null) ...[
                Text(
                  mobileText(context, '{files} files · {folders} folders', {
                    'files': plan!.fileCount,
                    'folders': plan.folderCount,
                  }),
                ),
                Text(
                  mobileText(context, 'ZIP size: {size} (no compression)', {
                    'size': mobileBinarySizeLabel(plan.archiveBytes),
                  }),
                ),
                OutlinedButton.icon(
                  onPressed: () => _showZipContents(plan),
                  icon: const Icon(Icons.list),
                  label: const MobileText('View archive contents'),
                ),
                const MobileText(
                  'The selected tree will be checked again before and after transfer. No files are modified on the Host.',
                ),
                FilledButton.icon(
                  key: const ValueKey('workspace-export-download'),
                  onPressed: _download,
                  icon: const Icon(Icons.download),
                  label: const MobileText('Download ZIP'),
                ),
                TextButton(
                  onPressed: _reviewZip,
                  child: const MobileText('Review again'),
                ),
              ] else if (ready == null) ...[
                const MobileText(
                  'Download the original file, not its preview. Nothing is sent to another app until you choose an action.',
                ),
                const SizedBox(height: 12),
                FilledButton.icon(
                  key: const ValueKey('workspace-export-download'),
                  onPressed: _download,
                  icon: const Icon(Icons.download),
                  label: const MobileText('Download file'),
                ),
              ] else ...[
                Text(ready.mimeType),
                if (_isZip)
                  Text(
                    mobileText(context, 'ZIP size: {size}', {
                      'size': mobileBinarySizeLabel(ready.sizeBytes),
                    }),
                  ),
                const SizedBox(height: 8),
                _action(
                  WorkspaceFileHandoffAction.save,
                  mobileText(context, 'Save to device'),
                  Icons.save_alt,
                  primary: true,
                ),
                _action(
                  WorkspaceFileHandoffAction.share,
                  mobileText(context, 'Share file'),
                  Icons.share_outlined,
                ),
                _action(
                  WorkspaceFileHandoffAction.open,
                  mobileText(context, 'Open in another app'),
                  Icons.open_in_new,
                ),
                const SizedBox(height: 8),
                const MobileText(
                  'The system receives a local copy. Editing it does not change the Host file.',
                ),
              ],
              if (_handingOff) const LinearProgressIndicator(),
              if (_notice != null && !_invalidated)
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
