import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_image_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_markdown_preview.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_markdown_document.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_directory_picker_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_diff_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_text_find_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_content_location_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_editor_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

enum _FilePreviewAction { rename, move, recovery, diff, copyPath, reload }

/// Explorer shortcuts enter the same verified viewer workflows as its menu.
enum WorkspaceFileShortcut { edit, rename, move, recovery }

class const WorkspaceFileViewerScreen({
  super.key,
  required final String hostId,
  required final String workspaceId,
  required final String relativePath,
  final MobileWorkspaceContentHit? contentHit,
  final bool embedded = false,
  final MobileWorkspaceTextPreview? initialPreview,
  final bool markdownTab = false,
  final String? markdownFragment,
  final WorkspaceFileShortcut? initialShortcut,
  final Widget Function(bool enabled)? searchNavigation,
  final bool searchNavigationBusy = false,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceFileViewerScreen> createState() =>
      _WorkspaceFileViewerScreenState();
}

class _WorkspaceFileViewerScreenState
    extends ConsumerState<WorkspaceFileViewerScreen> {
  static final Logger _logger = Logger('WorkspaceFileViewerScreen');
  late Future<MobileWorkspaceTextPreview> _preview;
  Future<MobileWorkspaceImagePreview>? _imagePreview;
  bool _markdownPreview = true;
  bool _renaming = false;
  bool _trashing = false;
  bool _moving = false;
  late bool _shortcutPending =
      widget.initialShortcut != null && !widget.embedded;
  late bool _showContentLocation = widget.contentHit != null;

  @override
  void initState() {
    super.initState();
    _preview = widget.initialPreview == null
        ? _startPreviewRead()
        : Future.value(widget.initialPreview!);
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
            content: Text(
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

  Future<MobileWorkspaceTextPreview> _readPreview() async {
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      final preview = await loadWorkspaceTextPreview(
        (offset, length) => client.readWorkspaceFile(
          workspaceId: widget.workspaceId,
          relativePath: widget.relativePath,
          offset: offset,
          length: length,
        ),
      );
      if (preview.relativePath != widget.relativePath) {
        throw const FormatException('Host returned another file.');
      }
      return preview;
    } on Object catch (error, stackTrace) {
      _logger.warning(
        'Could not preview mobile workspace file',
        error,
        stackTrace,
      );
      rethrow;
    }
  }

  Future<MobileWorkspaceImagePreview> _readImage() async {
    final client = await ref.read(
      hostConnectionControllerProvider(widget.hostId).future,
    );
    final preview = await loadWorkspaceImagePreview(
      (offset, length) => client.readWorkspaceFile(
        workspaceId: widget.workspaceId,
        relativePath: widget.relativePath,
        offset: offset,
        length: length,
      ),
    );
    if (widget.embedded && preview.relativePath != widget.relativePath) {
      throw const FormatException('Host returned another file.');
    }
    return preview;
  }

  Future<void> _renameText(String expectedSha256) async {
    if (_renaming || _trashing || _moving) return;
    final currentName = workspaceFileBaseName(widget.relativePath);
    var enteredName = currentName;
    final newName = await showDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Rename text file on host?'),
        scrollable: true,
        content: Column(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            const Text(
              'Only the filename changes. Existing destinations are never overwritten.',
            ),
            const SizedBox(height: 12),
            TextFormField(
              initialValue: currentName,
              autofocus: true,
              onChanged: (text) => enteredName = text,
              decoration: const InputDecoration(
                labelText: 'New filename',
                border: OutlineInputBorder(),
              ),
            ),
          ],
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(enteredName),
            child: const Text('Rename'),
          ),
        ],
      ),
    );
    if (!mounted || newName == null) return;
    if (newName == currentName || !isSafeMobileWorkspaceFileName(newName)) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(content: Text('Choose a different single filename.')),
      );
      return;
    }
    setState(() => _renaming = true);
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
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
            content: Text(
              'The file changed or the destination exists. Reopen and retry.',
            ),
          ),
        );
      }
    } on Object catch (error, trace) {
      _logger.warning('Mobile text rename failed', error, trace);
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text('Rename failed: $error')));
      }
    } finally {
      if (mounted) setState(() => _renaming = false);
    }
  }

  Future<void> _moveToTrash(String expectedSha256) async {
    if (_trashing || _renaming || _moving) return;
    final accepted = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Move text file to recovery storage?'),
        content: Text(
          '${widget.relativePath} will be removed from the workspace only after a verified backup is saved by the paired Runtime. You can restore it from Recoverable Files. Changes made after opening will block this action.',
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: const Text('Move to recovery'),
          ),
        ],
      ),
    );
    if (accepted != true || !mounted) return;
    setState(() => _trashing = true);
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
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
            content: Text('File changed on host. Reload before moving it.'),
          ),
        );
      }
    } on Object catch (error, trace) {
      _logger.warning('Mobile trash failed', error, trace);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text('Move to recovery failed: $error')),
        );
      }
    } finally {
      if (mounted) setState(() => _trashing = false);
    }
  }

  Future<void> _moveText(String expectedSha256) async {
    if (_moving || _trashing || _renaming) return;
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
        title: const Text('Move this text file on host?'),
        content: Text(
          'From: ${widget.relativePath}\nTo: $target\n\nThe original file will only be removed after its SHA-256 is rechecked and the destination is reserved without overwriting. Both folders must be on the same filesystem.',
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: const Text('Move'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    setState(() => _moving = true);
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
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
            content: Text(
              'File changed or destination already exists. Reopen and retry.',
            ),
          ),
        );
      }
    } on Object catch (error, trace) {
      _logger.warning('Mobile workspace file move failed', error, trace);
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text('Move failed: $error')));
      }
    } finally {
      if (mounted) setState(() => _moving = false);
    }
  }

  bool get _mutating => _renaming || _trashing || _moving;
  bool get _actionsDisabled =>
      _mutating || _shortcutPending || widget.searchNavigationBusy;

  void _reload() {
    if (_actionsDisabled) return;
    setState(() {
      _imagePreview = null;
      _preview = _startPreviewRead();
    });
  }

  Future<void> _edit(
    MobileWorkspaceTextPreview preview, {
    TextSelection? selection,
  }) async {
    if (_mutating || preview.originalSha256 == null) return;
    final saved = await Navigator.of(context).push<bool>(
      MaterialPageRoute<bool>(
        builder: (_) => WorkspaceTextEditorScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          relativePath: widget.relativePath,
          originalText: preview.text,
          originalSha256: preview.originalSha256!,
          initialSelection: selection,
        ),
      ),
    );
    if (saved == true && mounted) {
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

  Future<void> _fileAction(
    _FilePreviewAction action,
    MobileWorkspaceTextPreview? preview,
  ) async {
    if (_actionsDisabled) return;
    final sha = preview?.originalSha256;
    switch (action) {
      case _FilePreviewAction.rename:
        if (sha != null) await _renameText(sha);
      case _FilePreviewAction.move:
        if (sha != null) await _moveText(sha);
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
          ScaffoldMessenger.of(
            context,
          ).showSnackBar(const SnackBar(content: Text('Relative path copied')));
        }
      case _FilePreviewAction.reload:
        _reload();
    }
  }

  @override
  Widget build(BuildContext context) {
    final canDiff =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceFileDiff ==
        true;
    final canEdit =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceTextEdit ==
        true;
    final canRename =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceTextRename ==
        true;
    final canMove =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceTextMove ==
        true;
    final canTrash =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceTextTrash ==
        true;
    return FutureBuilder<MobileWorkspaceTextPreview>(
      future: _preview,
      builder: (context, snapshot) {
        // Do not expose stale edit/mutation actions while a reload is pending.
        final preview =
            snapshot.connectionState == ConnectionState.done &&
                !snapshot.hasError
            ? snapshot.data
            : null;
        final writable = preview?.originalSha256 != null;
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
                    tooltip: 'Find in file',
                    icon: const Icon(Icons.search),
                    onPressed: _actionsDisabled ? null : () => _find(preview!),
                  ),
                if (!widget.embedded && canEdit && writable)
                  IconButton(
                    tooltip: 'Edit text',
                    icon: const Icon(Icons.edit_outlined),
                    onPressed: _actionsDisabled ? null : () => _edit(preview!),
                  ),
                PopupMenuButton<_FilePreviewAction>(
                  tooltip: 'File actions',
                  enabled: !_actionsDisabled,
                  onSelected: (action) => _fileAction(action, preview),
                  itemBuilder: (_) => [
                    if (canDiff)
                      const PopupMenuItem(
                        value: _FilePreviewAction.diff,
                        child: ListTile(
                          dense: true,
                          leading: Icon(Icons.difference_outlined),
                          title: Text('View Git Changes'),
                        ),
                      ),
                    const PopupMenuItem(
                      value: _FilePreviewAction.copyPath,
                      child: ListTile(
                        dense: true,
                        leading: Icon(Icons.copy),
                        title: Text('Copy relative path'),
                      ),
                    ),
                    const PopupMenuItem(
                      value: _FilePreviewAction.reload,
                      child: ListTile(
                        dense: true,
                        leading: Icon(Icons.refresh),
                        title: Text('Reload file'),
                      ),
                    ),
                    if (!widget.embedded && canRename && writable)
                      const PopupMenuItem(
                        value: _FilePreviewAction.rename,
                        child: ListTile(
                          dense: true,
                          leading: Icon(Icons.drive_file_rename_outline),
                          title: Text('Rename file'),
                        ),
                      ),
                    if (!widget.embedded && canMove && writable)
                      const PopupMenuItem(
                        value: _FilePreviewAction.move,
                        child: ListTile(
                          dense: true,
                          leading: Icon(Icons.drive_file_move_outline),
                          title: Text('Move to folder'),
                        ),
                      ),
                    if (!widget.embedded && canTrash && writable)
                      const PopupMenuItem(
                        value: _FilePreviewAction.recovery,
                        child: ListTile(
                          dense: true,
                          leading: Icon(Icons.delete_outline),
                          title: Text('Move to recovery'),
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
                            Text('Unable to read file: ${snapshot.error}'),
                            TextButton.icon(
                              onPressed: _reload,
                              icon: const Icon(Icons.refresh),
                              label: const Text('Retry'),
                            ),
                          ],
                        ),
                      ),
                    );
                  }
                  if (preview == null) {
                    return const Center(child: CircularProgressIndicator());
                  }
                  if (widget.markdownTab && !preview.isText) {
                    return const Center(
                      child: Padding(
                        padding: AleraTokens.contentPadding,
                        child: Text(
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
                                label: Text(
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
                                          'Unable to preview image: ${imageSnapshot.error}',
                                        ),
                                      );
                                    }
                                    final image = imageSnapshot.data;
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
                                          errorBuilder: (_, _, _) => const Text(
                                            'This image cannot be decoded.',
                                          ),
                                        ),
                                      ),
                                    );
                                  },
                                )
                              : Center(
                                  child: Text(
                                    isSupportedMobileWorkspaceImageMime(
                                          preview.mimeType,
                                        )
                                        ? 'Image preview is limited to 4 MiB.'
                                        : 'This binary file type cannot be previewed.',
                                  ),
                                ),
                        )
                      else ...<Widget>[
                        if (preview.truncated)
                          const Padding(
                            padding: AleraTokens.contentPadding,
                            child: Text(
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
