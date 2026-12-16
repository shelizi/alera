import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_duplicate.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_browse_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_preview_reader.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_image_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_markdown_preview.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_markdown_document.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_file_export.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_export_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_directory_picker_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_diff_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_file_history_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_file_compare_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_file_latest_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_blame_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_text_find_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_content_location_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_editor_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

enum _FilePreviewAction {
  exportFile,
  rename,
  move,
  duplicate,
  saveCopy,
  recovery,
  diff,
  history,
  compareBranch,
  compareLatest,
  blame,
  copyPath,
  reload,
}

/// Explorer shortcuts enter the same verified viewer workflows as its menu.
enum WorkspaceFileShortcut { edit, rename, move, duplicate, recovery }

class const WorkspaceFileViewerScreen({
  super.key,
  required final String hostId,
  required final String workspaceId,
  required final String relativePath,
  final MobileWorkspaceContentHit? contentHit,
  final int? initialReviewLine,
  final MobileRuntimeClient? expectedClient,
  final bool embedded = false,
  final MobileWorkspaceTextPreview? initialPreview,
  final bool markdownTab = false,
  final String? markdownFragment,
  final WorkspaceFileShortcut? initialShortcut,
  final Widget Function(bool enabled)? searchNavigation,
  final bool searchNavigationBusy = false,
  final VoidCallback? onPotentialChange,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceFileViewerScreen> createState() =>
      _WorkspaceFileViewerScreenState();
}

class _WorkspaceFileViewerScreenState
    extends ConsumerState<WorkspaceFileViewerScreen> {
  static final Logger _logger = Logger('WorkspaceFileViewerScreen');
  late Future<MobileWorkspaceTextPreview> _preview;
  late final MobileWorkspaceBrowseCache _cache;
  MobileRuntimeClient? _source;
  MobileWorkspacePreviewReader? _reader;
  int _generation = 0;
  bool _previewReady = false;
  MobileFilePreviewScope get _scope =>
      (widget.hostId, widget.workspaceId, widget.relativePath);

  MobileRuntimeClient? _currentSource() {
    final state = ref.read(hostConnectionControllerProvider(widget.hostId));
    final client = state is AsyncData && !state.isLoading ? state.value : null;
    return widget.expectedClient == null ||
            identical(client, widget.expectedClient)
        ? client
        : null;
  }

  bool _isCurrent(int generation, Object? source) =>
      mounted &&
      generation == _generation &&
      source != null &&
      identical(source, _currentSource());

  void _potentialChange() {
    _cache.invalidateWorkspace(widget.hostId, widget.workspaceId);
    widget.onPotentialChange?.call();
  }

  Future<MobileWorkspaceImagePreview>? _imagePreview;
  bool _markdownPreview = true;
  bool _renaming = false;
  bool _trashing = false;
  bool _moving = false;
  bool _duplicating = false;
  bool _confirmingDuplicate = false;
  bool _copyFlowActive = false;
  bool _savingCopy = false;
  late bool _shortcutPending =
      widget.initialShortcut != null && !widget.embedded;
  late bool _showContentLocation =
      widget.contentHit != null || widget.initialReviewLine != null;

  @override
  void initState() {
    super.initState();
    _cache = ref.read(mobileWorkspaceBrowseCacheProvider);
    final initial = widget.initialPreview;
    final client = _currentSource();
    if (initial != null &&
        initial.relativePath == widget.relativePath &&
        client != null) {
      _source = client;
      _previewReady = true;
      _preview = Future.value(initial);
    } else {
      _preview = _startPreviewRead();
    }
    if (widget.initialShortcut != null && !widget.embedded) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) unawaited(_runInitialShortcut());
      });
    }
  }

  Future<void> _runInitialShortcut() async {
    final shortcut = widget.initialShortcut;
    try {
      final pending = _preview;
      final preview = await pending;
      if (!mounted ||
          !identical(_preview, pending) ||
          ModalRoute.of(context)?.isCurrent != true) {
        return;
      }
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!mounted || ModalRoute.of(context)?.isCurrent != true) return;
      final supported = switch (shortcut) {
        WorkspaceFileShortcut.edit => client.supportsWorkspaceTextEdit,
        WorkspaceFileShortcut.rename => client.supportsWorkspaceTextRename,
        WorkspaceFileShortcut.move => client.supportsWorkspaceTextMove,
        WorkspaceFileShortcut.duplicate => client.supportsWorkspaceTextCreate,
        WorkspaceFileShortcut.recovery => client.supportsWorkspaceTextTrash,
        null => false,
      };
      final hash = preview.originalSha256;
      setState(() => _shortcutPending = false);
      if (!supported ||
          !preview.isText ||
          hash == null ||
          preview.relativePath != widget.relativePath) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText(
              'This shortcut requires a complete supported UTF-8 text file.',
            ),
          ),
        );
        return;
      }
      switch (shortcut) {
        case WorkspaceFileShortcut.edit:
          await _edit(preview);
        case WorkspaceFileShortcut.rename:
          await _renameText(hash);
        case WorkspaceFileShortcut.move:
          await _moveText(hash);
        case WorkspaceFileShortcut.duplicate:
          await _duplicateText(preview);
        case WorkspaceFileShortcut.recovery:
          await _moveToTrash(hash);
        case null:
          break;
      }
    } on Object {
      // Read errors remain visible in FutureBuilder; never retry a mutation.
    } finally {
      if (mounted && _shortcutPending) setState(() => _shortcutPending = false);
    }
  }

  Future<MobileWorkspaceTextPreview> _startPreviewRead() {
    final future = _readPreview();
    // A fast Host error can arrive between setState and the next frame.
    // Keep the original failed future for FutureBuilder, but observe its
    // error immediately so it cannot escape as an uncaught async exception.
    unawaited(future.then<void>((_) {}, onError: (Object _, StackTrace _) {}));
    return future;
  }

  @override
  void dispose() {
    _generation++;
    _reader = null;
    super.dispose();
  }

  Future<MobileWorkspaceTextPreview> _readPreview() async {
    final generation = ++_generation;
    _previewReady = false;
    _reader = null;
    final scope = _scope;
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!_isCurrent(generation, client)) {
        throw StateError('File preview cancelled.');
      }
      _source = client;
      final reader = MobileWorkspacePreviewReader(
        (offset, length) => client.readWorkspaceFile(
          workspaceId: scope.$2,
          relativePath: scope.$3,
          offset: offset,
          length: length,
        ),
        isCancelled: () => !_isCurrent(generation, client),
      );
      _reader = reader;
      final result = await reader.readText();
      if (!_isCurrent(generation, client)) {
        throw StateError('File preview cancelled.');
      }
      if (result.relativePath != widget.relativePath) {
        throw const FormatException('Host returned another file.');
      }
      _cache.recordText(scope, client, result);
      _previewReady = true;
      return result;
    } on Object catch (error, stackTrace) {
      if (mounted && generation == _generation) {
        _logger.warning(
          'Could not preview mobile workspace file',
          error,
          stackTrace,
        );
      }
      rethrow;
    }
  }

  Future<MobileWorkspaceImagePreview> _readImage() async {
    final client = _source;
    final generation = _generation;
    final reader =
        _reader ??
        (client == null
            ? null
            : MobileWorkspacePreviewReader(
                (offset, length) => client.readWorkspaceFile(
                  workspaceId: widget.workspaceId,
                  relativePath: widget.relativePath,
                  offset: offset,
                  length: length,
                ),
                isCancelled: () => !_isCurrent(generation, client),
              ));
    if (reader == null || !_isCurrent(_generation, _source)) {
      throw StateError('File preview cancelled.');
    }
    try {
      return await reader.readImage();
    } on Object catch (error, trace) {
      _logger.warning('Could not preview workspace image', error, trace);
      rethrow;
    }
  }

  Future<void> _renameText(String expectedSha256) async {
    if (_renaming || _trashing || _moving) return;
    final generation = _generation;
    final source = _source;
    if (!_previewReady || !_isCurrent(generation, source)) return;
    final currentName = workspaceFileBaseName(widget.relativePath);
    var enteredName = currentName;
    final newName = await showDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        title: const MobileText('Rename text file on host?'),
        scrollable: true,
        content: Column(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            const MobileText(
              'Only the filename changes. Existing destinations are never overwritten.',
            ),
            const SizedBox(height: 12),
            TextFormField(
              initialValue: currentName,
              autofocus: true,
              onChanged: (text) => enteredName = text,
              decoration: InputDecoration(
                labelText: mobileText(context, 'New filename'),
                border: OutlineInputBorder(),
              ),
            ),
          ],
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(enteredName),
            child: const MobileText('Rename'),
          ),
        ],
      ),
    );
    if (!mounted || newName == null || !_isCurrent(generation, source)) return;
    if (newName == currentName || !isSafeMobileWorkspaceFileName(newName)) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(
          content: MobileText('Choose a different single filename.'),
        ),
      );
      return;
    }
    setState(() => _renaming = true);
    try {
      if (!_isCurrent(generation, source)) return;
      _potentialChange();
      final client = source!;
      await client.renameWorkspaceText(
        workspaceId: widget.workspaceId,
        relativePath: widget.relativePath,
        newName: newName,
        expectedSha256: expectedSha256,
      );
      if (mounted) Navigator.of(context).pop();
    } on MobileRuntimeConflictException catch (error, trace) {
      _logger.warning('Mobile text rename conflicted', error, trace);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText(
              'The file changed or the destination exists. Reopen and retry.',
            ),
          ),
        );
      }
    } on Object catch (error, trace) {
      _logger.warning('Mobile text rename failed', error, trace);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: MobileText(
              'Rename failed: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _renaming = false);
    }
  }

  Future<void> _moveToTrash(String expectedSha256) async {
    if (_trashing || _renaming || _moving) return;
    final generation = _generation;
    final source = _source;
    if (!_previewReady || !_isCurrent(generation, source)) return;
    final accepted = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const MobileText('Move text file to recovery storage?'),
        content: Text(
          mobileText(
            context,
            '{path} will be removed from the workspace only after a verified backup is saved by the paired Runtime. You can restore it from Recoverable Files. Changes made after opening will block this action.',
            {'path': widget.relativePath},
          ),
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: const MobileText('Move to recovery'),
          ),
        ],
      ),
    );
    if (accepted != true || !mounted || !_isCurrent(generation, source)) return;
    setState(() => _trashing = true);
    try {
      if (!_isCurrent(generation, source)) return;
      _potentialChange();
      final client = source!;
      await client.moveWorkspaceTextToTrash(
        workspaceId: widget.workspaceId,
        relativePath: widget.relativePath,
        expectedSha256: expectedSha256,
      );
      if (mounted) Navigator.of(context).pop();
    } on MobileRuntimeConflictException catch (error, trace) {
      _logger.warning('Mobile trash conflict', error, trace);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText(
              'File changed on host. Reload before moving it.',
            ),
          ),
        );
      }
    } on Object catch (error, trace) {
      _logger.warning('Mobile trash failed', error, trace);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: MobileText(
              'Move to recovery failed: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _trashing = false);
    }
  }

  Future<void> _moveText(String expectedSha256) async {
    if (_moving || _trashing || _renaming) return;
    final generation = _generation;
    final source = _source;
    if (!_previewReady || !_isCurrent(generation, source)) return;
    final original = widget.relativePath.replaceAll('\\', '/');
    final currentDir = original.contains('/')
        ? original.substring(0, original.lastIndexOf('/'))
        : '';
    final fileName = workspaceFileBaseName(widget.relativePath);
    final destinationDir = await Navigator.of(context).push<String>(
      MaterialPageRoute<String>(
        builder: (_) => WorkspaceDirectoryPickerScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          sourceDirectory: currentDir,
          fileName: fileName,
        ),
      ),
    );
    if (!mounted || destinationDir == null) return;
    final target = destinationDir.isEmpty
        ? fileName
        : '$destinationDir/$fileName';
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const MobileText('Move this text file on host?'),
        content: Text(
          mobileText(
            context,
            'From: {source}\nTo: {destination}\n\nThe original file will only be removed after its SHA-256 is rechecked and the destination is reserved without overwriting. Both folders must be on the same filesystem.',
            {'source': widget.relativePath, 'destination': target},
          ),
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: const MobileText('Move'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted || !_isCurrent(generation, source)) {
      return;
    }
    setState(() => _moving = true);
    try {
      if (!_isCurrent(generation, source)) return;
      _potentialChange();
      final client = source!;
      await client.moveWorkspaceText(
        workspaceId: widget.workspaceId,
        relativePath: widget.relativePath,
        destinationDirectory: destinationDir,
        expectedSha256: expectedSha256,
      );
      if (mounted) Navigator.of(context).pop();
    } on MobileRuntimeConflictException catch (error, trace) {
      _logger.warning('Mobile workspace file move conflicted', error, trace);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText(
              'File changed or destination already exists. Reopen and retry.',
            ),
          ),
        );
      }
    } on Object catch (error, trace) {
      _logger.warning('Mobile workspace file move failed', error, trace);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: MobileText(
              'Move failed: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _moving = false);
    }
  }

  Future<void> _duplicateText(MobileWorkspaceTextPreview preview) async {
    if (_mutating || _confirmingDuplicate || widget.embedded) return;
    final generation = _generation;
    final source = _source;
    if (source == null ||
        !source.supportsWorkspaceTextCreate ||
        !_previewReady ||
        !_isCurrent(generation, source) ||
        preview.relativePath != widget.relativePath ||
        ModalRoute.of(context)?.isCurrent != true) {
      return;
    }
    if (exactWorkspaceDuplicateText(preview) == null) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(
          content: MobileText(
            'Duplicate requires complete verified UTF-8 text.',
          ),
        ),
      );
      return;
    }
    final originalName = workspaceFileBaseName(widget.relativePath);
    var name = suggestWorkspaceDuplicateName(originalName);
    ScaffoldMessenger.of(context).clearSnackBars();
    _confirmingDuplicate = true;
    var attempted = false;
    try {
      final chosen = await showDialog<String>(
        context: context,
        builder: (dialogContext) => StatefulBuilder(
          builder: (context, update) => AlertDialog(
            title: const MobileText('Duplicate text file?'),
            scrollable: true,
            content: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              mainAxisSize: MainAxisSize.min,
              children: [
                MobileText(
                  'Source: {path}',
                  values: {'path': widget.relativePath},
                ),
                const SizedBox(height: 8),
                const MobileText(
                  'Create a copy of the reviewed contents in the same folder. Existing files will not be overwritten. File metadata is not copied.',
                ),
                const SizedBox(height: 12),
                TextFormField(
                  initialValue: name,
                  autofocus: true,
                  decoration: InputDecoration(
                    labelText: mobileText(context, 'Copy filename'),
                    border: OutlineInputBorder(),
                  ),
                  onChanged: (value) => update(() => name = value),
                ),
              ],
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.of(dialogContext).pop(),
                child: const MobileText('Cancel'),
              ),
              FilledButton(
                onPressed: isSafeWorkspaceDuplicateName(name, originalName)
                    ? () => Navigator.of(dialogContext).pop(name)
                    : null,
                child: const MobileText('Create copy'),
              ),
            ],
          ),
        ),
      );
      if (!mounted || chosen == null) return;
      setState(() => _duplicating = true);
      bool current() {
        if (!mounted) return false;
        return _isCurrent(generation, source) &&
            ModalRoute.of(context)?.isCurrent == true;
      }

      final receipt = await duplicateReviewedWorkspaceText(
        observed: preview,
        newName: chosen,
        scopeCurrent: current,
        reread: () => loadWorkspaceTextPreview((offset, length) {
          if (!current()) throw StateError('Connection or file changed.');
          return source.readWorkspaceFile(
            workspaceId: widget.workspaceId,
            relativePath: widget.relativePath,
            offset: offset,
            length: length,
          );
        }, maxBytes: maxMobileWorkspaceTextEditBytes),
        create: (path, text) {
          if (!current()) throw StateError('Connection or file changed.');
          attempted = true;
          _potentialChange();
          return source.createWorkspaceText(
            workspaceId: widget.workspaceId,
            relativePath: path,
            text: text,
          );
        },
      );
      if (!mounted || !current()) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: MobileText(
            'Created {path}',
            values: {'path': receipt.relativePath},
          ),
        ),
      );
      // Return to the directory so the newly created copy is visible.
      setState(() => _duplicating = false);
      Navigator.of(context).pop();
    } on MobileRuntimeConflictException catch (error, trace) {
      _logger.warning('Duplicate destination conflict', error, trace);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText(
              'Destination already exists. Choose another filename.',
            ),
          ),
        );
      }
    } on Object catch (error, trace) {
      _logger.warning('Duplicate not confirmed', error, trace);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: MobileText(
              attempted ? 'Copy not confirmed. Refresh before retrying.' : 'Source changed or unavailable. Reload and review before copying.',
            ),
          ),
        );
      }
    } finally {
      _confirmingDuplicate = false;
      if (mounted && _duplicating) setState(() => _duplicating = false);
    }
  }

  /// Copy the reviewed preview into another verified workspace folder.
  /// New Hosts bind the preview digest to the regular-copy source receipt;
  /// older Hosts may use the existing verified, no-clobber text-create path.
  Future<void> _savePreviewCopy(MobileWorkspaceTextPreview preview) async {
    if (_mutating ||
        _copyFlowActive ||
        _confirmingDuplicate ||
        widget.embedded) {
      return;
    }
    final generation = _generation;
    final scope = _scope;
    final source = _source;
    bool current() {
      if (!mounted) return false;
      return _previewReady &&
          _scope == scope &&
          _isCurrent(generation, source) &&
          preview.relativePath == widget.relativePath &&
          ModalRoute.of(context)?.isCurrent == true;
    }

    final hash = preview.originalSha256;
    if (source == null ||
        !current() ||
        hash == null ||
        exactWorkspaceDuplicateText(preview) == null ||
        !(source.supportsWorkspaceTextCreate ||
            source.supportsWorkspaceRegularCopy)) {
      return;
    }
    final slash = preview.relativePath.lastIndexOf('/');
    final directory = slash < 0 ? '' : preview.relativePath.substring(0, slash);
    final originalName = preview.relativePath.substring(slash + 1);
    var name = suggestWorkspaceDuplicateName(originalName);
    bool validName(String value) =>
        isSafeMobileWorkspaceFileName(value) &&
        utf8.encode(value).length <= 255;
    var attempted = false;
    setState(() => _copyFlowActive = true);
    try {
      final chosen = await showDialog<String>(
        context: context,
        builder: (dialog) => StatefulBuilder(
          builder: (context, update) => AlertDialog(
            title: const MobileText('Save copy as'),
            scrollable: true,
            content: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                MobileText(
                  'Source: {path}',
                  values: {'path': '/${preview.relativePath}'},
                ),
                const SizedBox(height: 12),
                TextFormField(
                  initialValue: name,
                  decoration: InputDecoration(
                    labelText: mobileText(context, 'Copy filename'),
                  ),
                  onChanged: (value) => update(() => name = value),
                ),
              ],
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.of(dialog).pop(),
                child: const MobileText('Cancel'),
              ),
              FilledButton(
                onPressed: validName(name)
                    ? () => Navigator.of(dialog).pop(name)
                    : null,
                child: const MobileText('Choose folder'),
              ),
            ],
          ),
        ),
      );
      if (!mounted || chosen == null || !current() || !validName(chosen)) {
        return;
      }
      final folder = await Navigator.of(context).push<String>(
        MaterialPageRoute<String>(
          builder: (_) => WorkspaceDirectoryPickerScreen(
            hostId: scope.$1,
            workspaceId: scope.$2,
            sourceDirectory: directory,
            fileName: chosen,
            allowSourceDirectory:
                chosen.toLowerCase() != originalName.toLowerCase(),
            // The copy is the only mutation in this workflow. A connection
            // change while picking a folder must not create a folder elsewhere.
            allowCreateFolder: false,
          ),
        ),
      );
      if (folder == null || !current()) return;
      final destination = workspaceCopyPath(
        preview.relativePath,
        folder,
        chosen,
      );
      MobileWorkspaceRegularRenameReview? review;
      if (source.supportsWorkspaceRegularCopy) {
        setState(() => _savingCopy = true);
        final selection = await source.selectWorkspaceRegularCopy(
          workspaceId: scope.$2,
          relativePath: scope.$3,
        );
        if (!current()) return;
        if (selection.workspaceId != scope.$2 ||
            selection.relativePath != scope.$3 ||
            selection.sizeBytes != preview.totalBytes ||
            (selection.sha256 != null && selection.sha256 != hash)) {
          throw StateError('Source changed. Reload before copying.');
        }
        if (selection.sha256 != null) {
          review = await source.reviewWorkspaceRegularCopy(
            source: selection,
            destinationDirectory: folder,
            newName: chosen,
          );
          if (!current()) return;
          if (review.workspaceId != scope.$2 ||
              review.relativePath != scope.$3 ||
              review.destination != destination ||
              review.sizeBytes != preview.totalBytes) {
            throw StateError('Host reviewed another file or destination.');
          }
        }
        setState(() => _savingCopy = false);
      }
      if (review == null && !source.supportsWorkspaceTextCreate) {
        throw UnsupportedError('Update the paired Host to copy reviewed text.');
      }
      if (!mounted || !current()) return;
      final approved = await showDialog<bool>(
        context: context,
        builder: (dialog) => AlertDialog(
          title: const MobileText('Confirm file copy'),
          scrollable: true,
          content: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              MobileText(
                'From: {path}',
                values: {'path': '/${preview.relativePath}'},
              ),
              const SizedBox(height: 8),
              MobileText('To: {path}', values: {'path': '/$destination'}),
              const SizedBox(height: 8),
              const MobileText(
                'The original stays unchanged. Existing files will not be overwritten.',
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(dialog).pop(false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.of(dialog).pop(true),
              child: const MobileText('Create copy'),
            ),
          ],
        ),
      );
      if (approved != true || !current()) return;
      setState(() => _savingCopy = true);
      if (review != null) {
        attempted = true;
        _potentialChange();
        final receipt = await source.copyWorkspaceRegularFile(review);
        if (receipt != destination) {
          throw StateError('Copy receipt did not match the destination.');
        }
      } else {
        await duplicateReviewedWorkspaceText(
          observed: preview,
          newName: chosen,
          destinationDirectory: folder,
          scopeCurrent: current,
          reread: () => loadWorkspaceTextPreview((offset, length) {
            if (!current()) throw StateError('Connection or file changed.');
            return source.readWorkspaceFile(
              workspaceId: scope.$2,
              relativePath: scope.$3,
              offset: offset,
              length: length,
            );
          }, maxBytes: maxMobileWorkspaceTextEditBytes),
          create: (path, text) {
            if (!current()) throw StateError('Connection or file changed.');
            attempted = true;
            _potentialChange();
            return source.createWorkspaceText(
              workspaceId: scope.$2,
              relativePath: path,
              text: text,
            );
          },
        );
      }
      if (mounted && current()) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: MobileText('Copied {path}', values: {'path': destination}),
          ),
        );
      }
    } on Object catch (error, trace) {
      _logger.warning('Preview copy not confirmed', error, trace);
      if (mounted && current()) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: MobileText(
              attempted ? 'Copy not confirmed. Refresh before retrying.' : 'Cannot review copy. Reload the source or choose another destination.',
            ),
          ),
        );
      }
    } finally {
      if (mounted) {
        setState(() {
          _copyFlowActive = false;
          _savingCopy = false;
        });
      }
    }
  }

  bool get _mutating =>
      _renaming || _trashing || _moving || _duplicating || _savingCopy;
  bool get _actionsDisabled =>
      _mutating ||
      _copyFlowActive ||
      _shortcutPending ||
      widget.searchNavigationBusy;

  void _reload({bool force = false}) {
    if (_actionsDisabled && !force) return;
    setState(() {
      _imagePreview = null;
      _preview = _startPreviewRead();
    });
  }

  Future<void> _edit(
    MobileWorkspaceTextPreview preview, {
    TextSelection? selection,
  }) async {
    if (_mutating ||
        preview.originalSha256 == null ||
        !_previewReady ||
        !_isCurrent(_generation, _source)) {
      return;
    }
    _potentialChange();
    // The editor may save repeatedly and then close with system Back.
    var savedDuringEdit = false;
    final saved = await Navigator.of(context).push<bool>(
      MaterialPageRoute<bool>(
        builder: (_) => WorkspaceTextEditorScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          relativePath: widget.relativePath,
          originalText: preview.text,
          originalSha256: preview.originalSha256!,
          initialSelection: selection,
          expectedClient: widget.expectedClient,
          onSaved: () => savedDuringEdit = true,
        ),
      ),
    );
    if ((saved == true || savedDuringEdit) && mounted) {
      _potentialChange();
      setState(() {
        _showContentLocation = false;
        _imagePreview = null;
        _preview = _startPreviewRead();
      });
    }
  }

  void _find(MobileWorkspaceTextPreview preview) {
    Navigator.of(context).push<void>(
      MaterialPageRoute<void>(
        builder: (_) => MobileWorkspaceTextFindScreen(
          relativePath: preview.relativePath,
          text: preview.text,
          truncated: preview.truncated,
        ),
      ),
    );
  }

  MobileWorkspaceDirectoryEntry _exportEntry(
    MobileWorkspaceTextPreview preview,
  ) => MobileWorkspaceDirectoryEntry(
    name: workspaceFileBaseName(preview.relativePath),
    relativePath: preview.relativePath,
    isDirectory: false,
    sizeBytes: preview.totalBytes,
  );

  Future<void> _export(MobileWorkspaceTextPreview preview) async {
    final client = _source;
    final generation = _generation;
    final entry = _exportEntry(preview);
    bool current() =>
        _previewReady &&
        _isCurrent(generation, client) &&
        preview.relativePath == widget.relativePath;
    if (client == null ||
        !current() ||
        _actionsDisabled ||
        !supportsWorkspaceFileHandoff ||
        !canExportWorkspaceEntry(entry)) {
      return;
    }
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceFileExportScreen(
          hostId: widget.hostId,
          entry: entry,
          isCurrent: current,
          read: (path, offset, length) {
            if (!current() || path != entry.relativePath) {
              throw StateError('File export scope changed.');
            }
            return client.readWorkspaceFile(
              workspaceId: widget.workspaceId,
              relativePath: path,
              offset: offset,
              length: length,
            );
          },
        ),
      ),
    );
  }

  Future<void> _fileAction(
    _FilePreviewAction action,
    MobileWorkspaceTextPreview? preview,
  ) async {
    if (_actionsDisabled) return;
    final sha = _previewReady && _isCurrent(_generation, _source)
        ? preview?.originalSha256
        : null;
    switch (action) {
      case _FilePreviewAction.exportFile:
        if (preview != null) await _export(preview);
      case _FilePreviewAction.rename:
        if (sha != null) await _renameText(sha);
      case _FilePreviewAction.move:
        if (sha != null) await _moveText(sha);
      case _FilePreviewAction.duplicate:
        if (sha != null && preview != null) await _duplicateText(preview);
      case _FilePreviewAction.saveCopy:
        if (sha != null && preview != null) await _savePreviewCopy(preview);
      case _FilePreviewAction.recovery:
        if (sha != null) await _moveToTrash(sha);
      case _FilePreviewAction.diff:
        await Navigator.of(context).push<void>(
          MaterialPageRoute<void>(
            builder: (_) => WorkspaceFileDiffScreen(
              hostId: widget.hostId,
              workspaceId: widget.workspaceId,
              relativePath: widget.relativePath,
            ),
          ),
        );
      case _FilePreviewAction.copyPath:
        await Clipboard.setData(ClipboardData(text: widget.relativePath));
        if (mounted) {
          ScaffoldMessenger.of(context).showSnackBar(
            const SnackBar(content: MobileText('Relative path copied')),
          );
        }
      case _FilePreviewAction.history:
        final client = _currentSource();
        if (client == null || !client.supportsWorkspaceGitFileHistory) return;
        await Navigator.of(context).push<void>(
          MaterialPageRoute<void>(
            builder: (_) => WorkspaceGitFileHistoryScreen(
              hostId: widget.hostId,
              workspaceId: widget.workspaceId,
              relativePath: widget.relativePath,
            ),
          ),
        );
      case _FilePreviewAction.reload:
        _reload();
      case _FilePreviewAction.blame:
        final client = _currentSource();
        if (client == null || !client.supportsWorkspaceGitBlame) return;
        await Navigator.of(context).push<void>(
          MaterialPageRoute<void>(
            builder: (_) => WorkspaceGitBlameScreen(
              hostId: widget.hostId,
              workspaceId: widget.workspaceId,
              relativePath: widget.relativePath,
            ),
          ),
        );
      case _FilePreviewAction.compareLatest:
        final client = _currentSource();
        if (client == null || !client.supportsWorkspaceGitFileLatest) return;
        await Navigator.of(context).push<void>(
          MaterialPageRoute<void>(
            builder: (_) => WorkspaceGitFileLatestScreen(
              hostId: widget.hostId,
              workspaceId: widget.workspaceId,
              relativePath: widget.relativePath,
            ),
          ),
        );
      case _FilePreviewAction.compareBranch:
        final client = _currentSource();
        if (client == null || !client.supportsWorkspaceGitFileCompare) return;
        await Navigator.of(context).push<void>(
          MaterialPageRoute<void>(
            builder: (_) => WorkspaceGitFileCompareScreen(
              hostId: widget.hostId,
              workspaceId: widget.workspaceId,
              relativePath: widget.relativePath,
            ),
          ),
        );
    }
  }

  @override
  Widget build(BuildContext context) {
    final connectionProvider = hostConnectionControllerProvider(widget.hostId);
    final connection = ref.watch(connectionProvider);
    final client = connection is AsyncData && !connection.isLoading
        ? connection.value
        : null;
    ref.listen(connectionProvider, (previous, next) {
      final nextClient = next is AsyncData && !next.isLoading
          ? next.value
          : null;
      if (nextClient == null) {
        _previewReady = false;
        return;
      }
      if ((_source != null &&
              (!identical(nextClient, _source) ||
                  previous?.isLoading == true ||
                  previous?.hasError == true)) ||
          (_source == null && previous?.hasError == true)) {
        _reload(force: true);
      }
    });
    final canDiff = client?.supportsWorkspaceFileDiff == true;
    final canEdit = client?.supportsWorkspaceTextEdit == true;
    final canRename = client?.supportsWorkspaceTextRename == true;
    final canMove = client?.supportsWorkspaceTextMove == true;
    final canTrash = client?.supportsWorkspaceTextTrash == true;
    return FutureBuilder<MobileWorkspaceTextPreview>(
      future: _preview,
      builder: (context, snapshot) {
        // Do not expose stale edit/mutation actions while a reload is pending.
        final preview =
            snapshot.connectionState == ConnectionState.done &&
                !snapshot.hasError &&
                _previewReady &&
                client != null &&
                identical(client, _source)
            ? snapshot.data
            : null;
        final writable = preview?.originalSha256 != null;
        final canExport =
            preview != null &&
            supportsWorkspaceFileHandoff &&
            canExportWorkspaceEntry(_exportEntry(preview));
        final markdown =
            preview?.isText == true &&
            isMarkdownWorkspaceFile(widget.relativePath);
        final title = workspaceFileBaseName(widget.relativePath);
        return PopScope(
          canPop: !_mutating,
          child: Scaffold(
            primary: !widget.embedded,
            bottomNavigationBar: widget.searchNavigation?.call(!_mutating),
            appBar: AppBar(
              primary: !widget.embedded,
              automaticallyImplyLeading: !widget.embedded,
              title: Tooltip(
                message: widget.relativePath,
                child: Text(title, overflow: TextOverflow.ellipsis),
              ),
              actions: [
                if (preview?.isText == true)
                  IconButton(
                    tooltip: mobileText(context, 'Find in file'),
                    icon: const Icon(Icons.search),
                    onPressed: _actionsDisabled ? null : () => _find(preview!),
                  ),
                if (!widget.embedded && canEdit && writable)
                  IconButton(
                    tooltip: mobileText(context, 'Edit text'),
                    icon: const Icon(Icons.edit_outlined),
                    onPressed: _actionsDisabled ? null : () => _edit(preview!),
                  ),
                PopupMenuButton<_FilePreviewAction>(
                  tooltip: mobileText(context, 'File actions'),
                  enabled: !_actionsDisabled,
                  onSelected: (action) => _fileAction(action, preview),
                  itemBuilder: (_) => [
                    if (canExport)
                      const PopupMenuItem(
                        value: _FilePreviewAction.exportFile,
                        child: ListTile(
                          dense: true,
                          leading: Icon(Icons.download),
                          title: MobileText('Download / export file'),
                        ),
                      ),
                    if (canDiff)
                      const PopupMenuItem(
                        value: _FilePreviewAction.diff,
                        child: ListTile(
                          dense: true,
                          leading: Icon(Icons.difference_outlined),
                          title: MobileText('View Git Changes'),
                        ),
                      ),
                    if (client?.supportsWorkspaceGitFileHistory == true &&
                        isMobileGitFileHistoryPath(widget.relativePath))
                      const PopupMenuItem(
                        value: _FilePreviewAction.history,
                        child: ListTile(
                          dense: true,
                          leading: Icon(Icons.history),
                          title: MobileText('View File History'),
                        ),
                      ),
                    if (client?.supportsWorkspaceGitFileLatest == true &&
                        isMobileGitFileHistoryPath(widget.relativePath))
                      const PopupMenuItem(
                        value: _FilePreviewAction.compareLatest,
                        child: ListTile(
                          dense: true,
                          leading: Icon(Icons.difference_outlined),
                          title: MobileText('Compare With Latest Git Revision'),
                        ),
                      ),
                    if (client?.supportsWorkspaceGitFileCompare == true &&
                        isMobileGitFileHistoryPath(widget.relativePath))
                      const PopupMenuItem(
                        value: _FilePreviewAction.compareBranch,
                        child: ListTile(
                          dense: true,
                          leading: Icon(Icons.compare_arrows),
                          title: MobileText('Compare With Branch'),
                        ),
                      ),
                    if (client?.supportsWorkspaceGitBlame == true &&
                        isMobileGitFileHistoryPath(widget.relativePath))
                      const PopupMenuItem(
                        value: _FilePreviewAction.blame,
                        child: ListTile(
                          dense: true,
                          leading: Icon(Icons.format_list_numbered),
                          title: MobileText('Git Blame'),
                        ),
                      ),
                    const PopupMenuItem(
                      value: _FilePreviewAction.copyPath,
                      child: ListTile(
                        dense: true,
                        leading: Icon(Icons.copy),
                        title: MobileText('Copy relative path'),
                      ),
                    ),
                    const PopupMenuItem(
                      value: _FilePreviewAction.reload,
                      child: ListTile(
                        dense: true,
                        leading: Icon(Icons.refresh),
                        title: MobileText('Reload file'),
                      ),
                    ),
                    if (!widget.embedded &&
                        writable &&
                        client?.supportsWorkspaceTextCreate == true &&
                        exactWorkspaceDuplicateText(preview!) != null)
                      const PopupMenuItem(
                        value: _FilePreviewAction.duplicate,
                        child: ListTile(
                          dense: true,
                          leading: Icon(Icons.copy_all_outlined),
                          title: MobileText('Duplicate text file'),
                        ),
                      ),
                    if (!widget.embedded && canRename && writable)
                      const PopupMenuItem(
                        value: _FilePreviewAction.rename,
                        child: ListTile(
                          dense: true,
                          leading: Icon(Icons.drive_file_rename_outline),
                          title: MobileText('Rename file'),
                        ),
                      ),
                    if (!widget.embedded &&
                        writable &&
                        preview?.isText == true &&
                        (client?.supportsWorkspaceTextCreate == true ||
                            client?.supportsWorkspaceRegularCopy == true) &&
                        exactWorkspaceDuplicateText(preview!) != null)
                      const PopupMenuItem(
                        value: _FilePreviewAction.saveCopy,
                        child: ListTile(
                          dense: true,
                          leading: Icon(Icons.file_copy_outlined),
                          title: MobileText('Save copy as'),
                        ),
                      ),
                    if (!widget.embedded && canMove && writable)
                      const PopupMenuItem(
                        value: _FilePreviewAction.move,
                        child: ListTile(
                          dense: true,
                          leading: Icon(Icons.drive_file_move_outline),
                          title: MobileText('Move to folder'),
                        ),
                      ),
                    if (!widget.embedded && canTrash && writable)
                      const PopupMenuItem(
                        value: _FilePreviewAction.recovery,
                        child: ListTile(
                          dense: true,
                          leading: Icon(Icons.delete_outline),
                          title: MobileText('Move to recovery'),
                        ),
                      ),
                  ],
                ),
              ],
            ),
            body: SafeArea(
              child: Builder(
                builder: (context) {
                  if (snapshot.hasError &&
                      snapshot.connectionState == ConnectionState.done) {
                    return Center(
                      child: Padding(
                        padding: AleraTokens.contentPadding,
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            MobileText(
                              'Unable to read file: {error}',
                              values: {'error': snapshot.error},
                            ),
                            TextButton.icon(
                              onPressed: _reload,
                              icon: const Icon(Icons.refresh),
                              label: const MobileText('Retry'),
                            ),
                          ],
                        ),
                      ),
                    );
                  }
                  if (preview == null) {
                    final cached =
                        !widget.embedded &&
                            !_showContentLocation &&
                            snapshot.connectionState != ConnectionState.done
                        ? _cache.text(_scope, client)
                        : null;
                    if (cached != null) {
                      return Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          const LinearProgressIndicator(
                            minHeight: AleraTokens.strokeSm,
                          ),
                          Padding(
                            padding: AleraTokens.contentPadding,
                            child: MobileText(
                              'Checking file… · Cached read-only preview',
                              key: const ValueKey(
                                'mobile-file-cache-verifying',
                              ),
                              style: Theme.of(context).textTheme.labelSmall,
                            ),
                          ),
                          Expanded(
                            child: SingleChildScrollView(
                              padding: AleraTokens.contentPadding,
                              child: SelectableText(
                                cached.text,
                                style: Theme.of(context).textTheme.bodySmall
                                    ?.copyWith(
                                      fontFamily: AleraTokens.monoFontFamily,
                                    ),
                              ),
                            ),
                          ),
                        ],
                      );
                    }
                    if (connection.hasError) {
                      return Center(
                        child: TextButton.icon(
                          onPressed: _reload,
                          icon: const Icon(Icons.refresh),
                          label: const MobileText('Retry connection'),
                        ),
                      );
                    }
                    return const Center(child: CircularProgressIndicator());
                  }
                  if (widget.markdownTab && !preview.isText) {
                    return const Center(
                      child: Padding(
                        padding: AleraTokens.contentPadding,
                        child: MobileText(
                          'The saved Markdown file is not text.',
                          textAlign: TextAlign.center,
                        ),
                      ),
                    );
                  }
                  if (_showContentLocation && widget.contentHit != null) {
                    return MobileWorkspaceContentLocationView(
                      preview: preview,
                      hit: widget.contentHit!,
                      openFile: () =>
                          setState(() => _showContentLocation = false),
                      editSelection: canEdit && writable && !_actionsDisabled
                          ? (selection) => _edit(preview, selection: selection)
                          : null,
                    );
                  }
                  if (_showContentLocation &&
                      widget.initialReviewLine != null) {
                    return MobileWorkspaceContentLocationView.reviewLine(
                      key: ObjectKey(preview),
                      preview: preview,
                      reviewLine: widget.initialReviewLine!,
                      openFile: () =>
                          setState(() => _showContentLocation = false),
                      editSelection: canEdit && writable && !_actionsDisabled
                          ? (selection) => _edit(preview, selection: selection)
                          : null,
                    );
                  }
                  return Column(
                    crossAxisAlignment: .stretch,
                    children: <Widget>[
                      if (_mutating)
                        const LinearProgressIndicator(minHeight: 2),
                      Padding(
                        padding: const EdgeInsets.symmetric(
                          horizontal: AleraTokens.space12,
                          vertical: AleraTokens.space4,
                        ),
                        child: Row(
                          children: [
                            Expanded(
                              child: Tooltip(
                                message: preview.relativePath,
                                child: Text(
                                  '${preview.relativePath} · ${_fileSize(preview.totalBytes)}',
                                  maxLines: 2,
                                  overflow: TextOverflow.ellipsis,
                                  style: Theme.of(context).textTheme.bodySmall
                                      ?.copyWith(
                                        color: AleraTokens.foregroundMuted,
                                      ),
                                ),
                              ),
                            ),
                            if (markdown)
                              TextButton.icon(
                                icon: Icon(
                                  _markdownPreview
                                      ? Icons.code
                                      : Icons.article_outlined,
                                  size: 18,
                                ),
                                label: MobileText(
                                  _markdownPreview ? 'Source' : 'Preview',
                                ),
                                onPressed: () => setState(
                                  () => _markdownPreview = !_markdownPreview,
                                ),
                              ),
                          ],
                        ),
                      ),
                      const Divider(height: 1),
                      if (!preview.isText)
                        Expanded(
                          child:
                              isSupportedMobileWorkspaceImageMime(
                                    preview.mimeType,
                                  ) &&
                                  preview.totalBytes <=
                                      maxMobileWorkspaceImagePreviewBytes
                              ? FutureBuilder<MobileWorkspaceImagePreview>(
                                  future: _imagePreview ??= _readImage(),
                                  builder: (context, imageSnapshot) {
                                    if (imageSnapshot.hasError) {
                                      return Center(
                                        child: Text(
                                          mobileText(
                                            context,
                                            'Unable to preview image: {error}',
                                            {'error': imageSnapshot.error},
                                          ),
                                        ),
                                      );
                                    }
                                    final image =
                                        imageSnapshot.connectionState ==
                                            ConnectionState.done
                                        ? imageSnapshot.data
                                        : null;
                                    if (image == null) {
                                      return const Center(
                                        child: CircularProgressIndicator(),
                                      );
                                    }
                                    return InteractiveViewer(
                                      minScale: 0.5,
                                      maxScale: 5,
                                      child: Center(
                                        child: Image.memory(
                                          image.bytes,
                                          fit: BoxFit.contain,
                                          cacheWidth: 2048,
                                          cacheHeight: 2048,
                                          errorBuilder: (_, _, _) =>
                                              const MobileText(
                                                'This image cannot be decoded.',
                                              ),
                                        ),
                                      ),
                                    );
                                  },
                                )
                              : Center(
                                  child: SingleChildScrollView(
                                    padding: const EdgeInsets.all(16),
                                    child: Column(
                                      mainAxisSize: MainAxisSize.min,
                                      children: [
                                        Text(
                                          isSupportedMobileWorkspaceImageMime(
                                                preview.mimeType,
                                              )
                                              ? 'Image preview is limited to 4 MiB.'
                                              : 'This binary file type cannot be previewed.',
                                          textAlign: TextAlign.center,
                                        ),
                                        if (canExport) ...[
                                          const SizedBox(height: 12),
                                          FilledButton.icon(
                                            onPressed: _actionsDisabled
                                                ? null
                                                : () => _export(preview),
                                            icon: const Icon(Icons.open_in_new),
                                            label: const MobileText(
                                              'Download / open with system',
                                            ),
                                          ),
                                        ],
                                      ],
                                    ),
                                  ),
                                ),
                        )
                      else ...<Widget>[
                        if (preview.truncated)
                          const Padding(
                            padding: AleraTokens.contentPadding,
                            child: MobileText(
                              'Showing the first 512 KiB (read-only).',
                            ),
                          ),
                        Expanded(
                          child: SingleChildScrollView(
                            padding: AleraTokens.contentPadding,
                            child:
                                _markdownPreview &&
                                    isMarkdownWorkspaceFile(widget.relativePath)
                                ? (widget.markdownTab
                                      ? MobileMarkdownDocument(
                                          source: preview.text,
                                          fragment: widget.markdownFragment,
                                          truncated: preview.truncated,
                                        )
                                      : SelectableText.rich(
                                          TextSpan(
                                            children: <TextSpan>[
                                              for (final line
                                                  in parsePassiveMarkdown(
                                                    preview.text,
                                                  ))
                                                TextSpan(
                                                  text: '${line.text}\n',
                                                  style: TextStyle(
                                                    fontWeight:
                                                        line.kind == .heading
                                                        ? FontWeight.bold
                                                        : FontWeight.normal,
                                                    fontStyle:
                                                        line.kind == .quote
                                                        ? FontStyle.italic
                                                        : FontStyle.normal,
                                                    fontSize:
                                                        line.kind == .heading
                                                        ? (line.level <= 2
                                                              ? 19
                                                              : 15)
                                                        : 13,
                                                    fontFamily:
                                                        line.kind == .code
                                                        ? AleraTokens
                                                              .monoFontFamily
                                                        : null,
                                                    color: line.kind == .code
                                                        ? Theme.of(context)
                                                              .colorScheme
                                                              .primary
                                                        : null,
                                                  ),
                                                ),
                                            ],
                                          ),
                                          style: Theme.of(context)
                                              .textTheme
                                              .bodySmall,
                                        ))
                                : SelectableText(
                                    preview.text,
                                    style: Theme.of(context).textTheme.bodySmall
                                        ?.copyWith(
                                          fontFamily:
                                              AleraTokens.monoFontFamily,
                                        ),
                                  ),
                          ),
                        ),
                      ],
                    ],
                  );
                },
              ),
            ),
          ),
        );
      },
    );
  }

  String _fileSize(int bytes) => bytes < 1024
      ? '$bytes B'
      : bytes < 1024 * 1024
      ? '${(bytes / 1024).toStringAsFixed(1)} KiB'
      : '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MiB';
}
