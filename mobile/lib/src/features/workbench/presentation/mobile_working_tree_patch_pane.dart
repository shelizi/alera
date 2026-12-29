import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:crypto/crypto.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_read_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_edit_target.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_lines.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_restore.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_browse_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_editor_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// Shared working-tree patch pane. Scope/connection changes replace the entire
/// state; a same-scope refresh retains the viewer until the Host answers.
class MobileWorkingTreePatchPane extends ConsumerStatefulWidget {
  const MobileWorkingTreePatchPane({
    super.key,
    required this.client,
    required this.hostId,
    required this.workspaceId,
    required this.relativePath,
    required this.area,
    required this.fullContext,
    required this.refreshEpoch,
    this.catalogUpdating = false,
    this.visitScope,
    this.editTargetBlocked,
    this.onFileSaved,
    this.readOnly = false,
    required this.emptyMessage,
    required this.errorPrefix,
  });

  final MobileRuntimeClient client;
  final String hostId;
  final String workspaceId;
  final String relativePath;
  final MobileGitDiffArea? area;
  final bool fullContext;
  final int refreshEpoch;
  final bool catalogUpdating;
  final Object? visitScope;
  final bool Function(String path)? editTargetBlocked;
  final VoidCallback? onFileSaved;

  /// Offers no staging and no editing.
  final bool readOnly;
  final String emptyMessage;
  final String errorPrefix;

  MobileGitReadKey get readKey => (
    host: hostId,
    workspace: workspaceId,
    view: 'workingTreePatch',
    perspective: (relativePath, area, fullContext),
  );

  MobileGitReadKey get viewportKey => (
    host: hostId,
    workspace: workspaceId,
    view: 'workingTreeViewport',
    perspective: (readKey.perspective, visitScope),
  );

  @override
  ConsumerState<MobileWorkingTreePatchPane> createState() => _PaneState();
}

class _PaneState extends ConsumerState<MobileWorkingTreePatchPane> {
  static final _logger = Logger('MobileWorkingTreePatchPane');
  late final _cache = ref.read(mobileGitReadCacheProvider);
  late Future<MobileWorkspaceFileDiff> _read;
  MobileWorkspaceFileDiff? _initial;
  MobileGitPatchViewport? _viewport;
  bool _openingEditor = false;
  bool _choosingRestoreLine = false;

  Future<void> _partialStage(
    MobileWorkspaceFileDiff original,
    MobileGitPatchLine anchor,
    bool singleLine,
  ) async {
    if (_openingEditor || original.truncated || widget.catalogUpdating) return;
    final area = widget.area;
    if (area != .staged && area != .unstaged) return;
    final client = widget.client;
    if (!client.supportsWorkspaceGitPartialStage) return;
    final key = widget.readKey;
    final read = _read;
    final epoch = widget.refreshEpoch;
    final blocked = widget.editTargetBlocked;
    final notifySaved = widget.onFileSaved;
    final provider = hostConnectionControllerProvider(widget.hostId);
    bool current() {
      if (!mounted ||
          widget.readKey != key ||
          !identical(client, widget.client) ||
          !identical(read, _read) ||
          widget.refreshEpoch != epoch ||
          widget.catalogUpdating) {
        return false;
      }
      final connection = ref.read(provider);
      return connection is AsyncData &&
          !connection.isLoading &&
          identical(connection.value, client);
    }

    void notice(String message) {
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text(mobileText(context, message))));
      }
    }

    if (!current()) return;
    if (blocked?.call(original.relativePath) == true) {
      notice(
        'This file already has an unsaved editor draft. Return to that editor.',
      );
      return;
    }
    final stage = area == .unstaged;
    final verb = mobileText(context, stage ? 'Stage' : 'Unstage');
    setState(() => _openingEditor = true);
    var applying = false;
    try {
      final before = anchor.kind == .removed;
      final selection = MobileGitPartialStageSelection(
        workspaceId: key.workspace,
        relativePath: original.relativePath,
        area: area!,
        fullContext: original.fullContext,
        patchSha256: sha256.convert(utf8.encode(original.patch)).toString(),
        anchorSide: before ? 'before' : 'after',
        anchorLine: (before ? anchor.oldLineNumber : anchor.newLineNumber)!,
        anchorText: anchor.text,
      );
      var review = await client.reviewPartialStage(selection);
      if (!mounted ||
          !current() ||
          ModalRoute.of(context)?.isCurrent == false) {
        return;
      }
      if (singleLine) {
        if (review.choices.isEmpty) {
          notice(
            'This block cannot be split safely. Select the whole change block.',
          );
          return;
        }
        setState(() => _choosingRestoreLine = true);
        final index = await showModalBottomSheet<int>(
          context: context,
          useSafeArea: true,
          isScrollControlled: true,
          builder: (context) => FractionallySizedBox(
            heightFactor: .75,
            child: Column(
              children: [
                Padding(
                  padding: const EdgeInsets.all(12),
                  child: Text(
                    mobileText(context, 'Choose one line to {verb}', {
                      'verb': verb,
                    }),
                  ),
                ),
                Expanded(
                  child: ListView.builder(
                    itemCount: review.choices.length,
                    itemBuilder: (context, i) {
                      final choice = review.choices[i];
                      return ListTile(
                        title: Text(
                          mobileText(context, 'Change line {line}', {
                            'line': i + 1,
                          }),
                        ),
                        subtitle: Text(
                          [
                            if (choice.before case final text?)
                              mobileText(context, 'Before: {text}', {
                                'text': text,
                              }),
                            if (choice.after case final text?)
                              mobileText(context, 'After: {text}', {
                                'text': text,
                              }),
                          ].join('\n'),
                          maxLines: 5,
                          overflow: TextOverflow.ellipsis,
                        ),
                        onTap: () => Navigator.pop(context, i),
                      );
                    },
                  ),
                ),
              ],
            ),
          ),
        );
        if (mounted) setState(() => _choosingRestoreLine = false);
        if (index == null ||
            !mounted ||
            !current() ||
            ModalRoute.of(context)?.isCurrent == false) {
          return;
        }
        final choice = review.choices[index];
        review = await client.reviewPartialStage(selection.chooseLine(index));
        if (!mounted ||
            !current() ||
            ModalRoute.of(context)?.isCurrent == false) {
          return;
        }
        if (review.choices[index] != choice) {
          notice('The selected line changed. Refresh before continuing.');
          return;
        }
      }
      final choice = review.selection.lineIndex == null
          ? null
          : review.choices[review.selection.lineIndex!];
      setState(() => _choosingRestoreLine = true);
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text(
            mobileText(context, '{verb} {target}?', {
              'verb': verb,
              'target': mobileText(
                context,
                choice == null ? 'change block' : 'selected line',
              ),
            }),
          ),
          content: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(original.relativePath),
                const SizedBox(height: 8),
                if (choice == null)
                  Text(
                    mobileText(
                      context,
                      '{removed} removed · {added} added lines',
                      {
                        'removed': review.removedCount,
                        'added': review.addedCount,
                      },
                    ),
                  )
                else ...[
                  if (choice.before case final text?)
                    Text(mobileText(context, 'Before: {text}', {'text': text})),
                  if (choice.after case final text?)
                    Text(mobileText(context, 'After: {text}', {'text': text})),
                ],
                const SizedBox(height: 8),
                const MobileText(
                  'Only the Git index will change. The working file and other staged changes are preserved.',
                ),
              ],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: Text(verb),
            ),
          ],
        ),
      );
      if (mounted) setState(() => _choosingRestoreLine = false);
      if (confirmed != true ||
          !mounted ||
          !current() ||
          ModalRoute.of(context)?.isCurrent == false) {
        return;
      }
      if (blocked?.call(original.relativePath) == true) {
        notice('The file has an unsaved editor draft. Review again.');
        return;
      }
      applying = true;
      await client.applyPartialStage(review, confirmed: true);
      _cache.invalidateWorkingTree(key.host, key.workspace);
      if (current()) {
        setState(() => _start(initial: false));
        notifySaved?.call();
        notice(stage ? 'Selected change staged.' : 'Selected change unstaged.');
      }
    } on Object catch (error, stackTrace) {
      _logger.warning(
        'Could not review or apply a partial Git change.',
        error,
        stackTrace,
      );
      if (applying) {
        _cache.invalidateWorkingTree(key.host, key.workspace);
        if (current()) {
          setState(() => _start(initial: false));
          notifySaved?.call();
          notice(
            'Could not confirm the Git index update. Refresh before retrying.',
          );
        }
      } else if (current()) {
        notice('Unable to review selected change. Refresh and retry.');
      }
    } finally {
      if (mounted) {
        setState(() {
          _openingEditor = false;
          _choosingRestoreLine = false;
        });
      }
    }
  }

  Future<MobileWorkspaceFileDiff> _fetchPatch(
    MobileRuntimeClient client,
    MobileGitReadKey key,
    String path,
    MobileGitDiffArea? area,
    bool fullContext,
  ) async {
    if (area != null && !client.supportsWorkspaceGitDiffArea) {
      throw StateError('Update the Host to view this exact change area.');
    }
    final result = area != null
        ? await client.diffWorkspaceFileArea(
            workspaceId: key.workspace,
            relativePath: path,
            area: area,
            fullContext: fullContext,
          )
        : fullContext
        ? await client.diffWorkspaceFileFullContext(
            workspaceId: key.workspace,
            relativePath: path,
          )
        : await client.diffWorkspaceFile(
            workspaceId: key.workspace,
            relativePath: path,
          );
    if (result.relativePath != path ||
        result.area != area?.name ||
        result.fullContext != fullContext) {
      throw StateError('Git patch does not match the selected file and area.');
    }
    return result;
  }

  Future<void> _edit(
    MobileWorkspaceFileDiff original,
    MobileGitPatchEditTarget? target, {
    MobileGitPatchLine? restoreAnchor,
    bool singleLine = false,
  }) async {
    if (_openingEditor ||
        original.truncated ||
        widget.catalogUpdating ||
        widget.area == MobileGitDiffArea.staged) {
      return;
    }
    final client = widget.client;
    final key = widget.readKey;
    final read = _read;
    final path = widget.relativePath;
    final area = widget.area;
    final fullContext = widget.fullContext;
    final epoch = widget.refreshEpoch;
    if (restoreAnchor != null &&
        (area != MobileGitDiffArea.unstaged ||
            !client.supportsWorkspaceGitFullContext)) {
      return;
    }
    final blocked = widget.editTargetBlocked;
    final notifySaved = widget.onFileSaved;
    final browse = ref.read(mobileWorkspaceBrowseCacheProvider);
    final provider = hostConnectionControllerProvider(widget.hostId);
    bool current() {
      if (!mounted ||
          widget.readKey != key ||
          !identical(client, widget.client) ||
          !identical(read, _read) ||
          widget.refreshEpoch != epoch ||
          widget.catalogUpdating) {
        return false;
      }
      final connection = ref.read(provider);
      return connection is AsyncData &&
          !connection.isLoading &&
          identical(connection.value, client);
    }

    void notice(String message) {
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text(mobileText(context, message))));
      }
    }

    if (!current() ||
        !client.supportsWorkspaceTextEdit ||
        !client.supportsCodexWorkspaceFiles) {
      return;
    }
    if (blocked?.call(path) == true) {
      notice(
        'This file already has an unsaved editor draft. Return to that editor.',
      );
      return;
    }
    setState(() => _openingEditor = true);
    var saved = false;
    try {
      final preview = await loadWorkspaceTextPreview(
        (offset, length) => client.readWorkspaceFile(
          workspaceId: key.workspace,
          relativePath: path,
          offset: offset,
          length: length,
        ),
        maxBytes: maxMobileWorkspaceTextEditBytes,
      );
      if (!mounted ||
          !current() ||
          ModalRoute.of(context)?.isCurrent == false) {
        return;
      }
      if (preview.relativePath != path ||
          !preview.isText ||
          preview.truncated ||
          preview.originalSha256 == null) {
        notice(
          'Only complete UTF-8 working files up to 256 KiB can be edited.',
        );
        return;
      }
      final offset = target == null
          ? null
          : mobileGitPatchEditOffset(preview.text, target);
      // A cached/old patch is display-only. Re-read the exact Git area after
      // fetching the file, then require the same patch and new-side evidence.
      final fresh = await _fetchPatch(client, key, path, area, fullContext);
      if (!mounted ||
          !current() ||
          ModalRoute.of(context)?.isCurrent == false) {
        return;
      }
      if (fresh.truncated ||
          fresh.patch != original.patch ||
          (target != null && offset == null)) {
        notice(
          'The working diff changed. Review the refreshed diff before editing.',
        );
        setState(() => _start(initial: false));
        return;
      }
      MobileGitRestoredDraft? restored;
      MobileWorkspaceFileDiff? restoreSnapshot;
      String? restoreDescription;
      if (restoreAnchor != null) {
        final complete = fullContext
            ? fresh
            : await _fetchPatch(client, key, path, area, true);
        if (!mounted ||
            !current() ||
            ModalRoute.of(context)?.isCurrent == false) {
          return;
        }
        if (complete.truncated) {
          notice('Full-file diff is incomplete. Use the text editor instead.');
          return;
        }
        final plan = prepareMobileGitRestore(
          relativePath: path,
          selectedPatch: fresh.patch,
          fullPatch: complete.patch,
          workingText: preview.text,
          anchor: restoreAnchor,
        );
        int? lineIndex;
        if (singleLine) {
          if (plan.selectableLines == 0) {
            notice(
              'This replacement has unequal line counts. Restore the whole change block instead.',
            );
            return;
          }
          setState(() => _choosingRestoreLine = true);
          lineIndex = await showModalBottomSheet<int>(
            context: context,
            useSafeArea: true,
            isScrollControlled: true,
            builder: (context) => FractionallySizedBox(
              heightFactor: .75,
              child: Column(
                children: [
                  const Padding(
                    padding: EdgeInsets.all(12),
                    child: MobileText('Choose a line to restore to draft'),
                  ),
                  Expanded(
                    child: ListView.builder(
                      itemCount: plan.selectableLines,
                      itemBuilder: (context, index) => ListTile(
                        title: Text(
                          mobileText(context, 'Change line {line}', {
                            'line': index + 1,
                          }),
                        ),
                        subtitle: Text(
                          [
                            if (plan.newLine(index) case final next?)
                              mobileText(context, 'Current: {text}', {
                                'text': next,
                              }),
                            if (plan.oldLine(index) case final previous?)
                              mobileText(context, 'Restore: {text}', {
                                'text': previous,
                              }),
                            if (plan.oldLine(index) == null)
                              mobileText(context, 'Remove this added line'),
                          ].join('\n'),
                          maxLines: 5,
                          overflow: TextOverflow.ellipsis,
                        ),
                        onTap: () => Navigator.pop(context, index),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          );
          if (mounted) setState(() => _choosingRestoreLine = false);
          if (lineIndex == null ||
              !mounted ||
              !current() ||
              ModalRoute.of(context)?.isCurrent == false) {
            return;
          }
        }
        restored = plan.restore(lineIndex: lineIndex);
        restoreDescription = mobileText(
          context,
          singleLine
              ? 'Selected line restored to draft'
              : 'Change block restored to draft',
        );
        restoreSnapshot = complete;
      }
      if (blocked?.call(path) == true) {
        notice(
          'This file already has an unsaved editor draft. Return to that editor.',
        );
        return;
      }
      if (!mounted) return;
      await Navigator.of(context).push<bool>(
        MaterialPageRoute<bool>(
          builder: (_) => WorkspaceTextEditorScreen(
            hostId: key.host,
            workspaceId: key.workspace,
            relativePath: path,
            originalText: preview.text,
            originalSha256: preview.originalSha256!,
            initialSelection: offset == null
                ? null
                : TextSelection.collapsed(offset: offset),
            initialDraft: restored == null
                ? null
                : TextEditingValue(
                    text: restored.text,
                    selection: TextSelection.collapsed(offset: restored.offset),
                  ),
            initialAutosaveBlocked: restored != null,
            restoreDraftDescription: restoreDescription,
            validateRestoreSnapshot: restoreSnapshot == null
                ? null
                : () async {
                    final latest = await _fetchPatch(
                      client,
                      key,
                      path,
                      area,
                      true,
                    );
                    if (latest.truncated ||
                        latest.patch != restoreSnapshot!.patch) {
                      throw StateError(
                        'The index or working diff changed. Copy your draft and prepare restoration again.',
                      );
                    }
                  },
            expectedClient: client,
            diffReference: restoreSnapshot ?? fresh,
            diffReferenceLine: target?.line ?? restoreAnchor?.newLineNumber,
            navigationTargetBlocked: blocked,
            onSaved: () {
              saved = true;
              _cache.invalidateWorkingTree(key.host, key.workspace);
              browse.invalidateWorkspace(key.host, key.workspace);
            },
          ),
        ),
      );
      if (saved && current()) {
        setState(() => _start(initial: false));
        notifySaved?.call();
      }
    } on FormatException catch (error, stackTrace) {
      _logger.warning(
        'Could not open working text from the Git diff.',
        error,
        stackTrace,
      );
      if (current()) {
        notice(
          'Unable to open the current working file. Refresh the diff and retry.',
        );
      }
    } on Object catch (error, stackTrace) {
      _logger.warning(
        'Could not open working text from the Git diff.',
        error,
        stackTrace,
      );
      if (current()) {
        notice(
          'Unable to open the current working file. Refresh the diff and retry.',
        );
      }
    } finally {
      if (mounted) {
        setState(() {
          _openingEditor = false;
          _choosingRestoreLine = false;
        });
      }
    }
  }

  @override
  void initState() {
    super.initState();
    _start(initial: true);
  }

  @override
  void didUpdateWidget(covariant MobileWorkingTreePatchPane oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.readKey != widget.readKey ||
        oldWidget.viewportKey != widget.viewportKey ||
        !identical(oldWidget.client, widget.client)) {
      _start(initial: true);
    } else if (oldWidget.refreshEpoch != widget.refreshEpoch) {
      _start(initial: false);
    }
  }

  void _start({required bool initial}) {
    final key = widget.readKey;
    final client = widget.client;
    final path = widget.relativePath;
    final area = widget.area;
    final fullContext = widget.fullContext;
    _initial = _cache.peek<MobileWorkspaceFileDiff>(key, client);
    _viewport = _cache.peek<MobileGitPatchViewport>(widget.viewportKey, client);
    _read = _cache.load(
      key,
      client,
      () => _fetchPatch(client, key, path, area, fullContext),
      joinInitial: initial,
      discardOnError: true,
    );
    // Observe a synchronous failure before FutureBuilder subscribes.
    _read.then<void>(
      (_) {},
      onError: (Object error, StackTrace stackTrace) {
        _logger.warning('Could not load Git diff.', error, stackTrace);
      },
    );
  }

  @override
  Widget build(BuildContext context) => FutureBuilder<MobileWorkspaceFileDiff>(
    key: ValueKey((widget.viewportKey, widget.client)),
    future: _read,
    initialData: _initial,
    builder: (context, snapshot) {
      final waiting = snapshot.connectionState != ConnectionState.done;
      if (!waiting && snapshot.hasError) {
        return Center(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                mobileText(context, widget.errorPrefix),
                textAlign: TextAlign.center,
              ),
              TextButton.icon(
                icon: const Icon(Icons.refresh),
                label: const MobileText('Retry'),
                onPressed: () => setState(() => _start(initial: false)),
              ),
            ],
          ),
        );
      }
      final diff = snapshot.data;
      if (diff == null) return const Center(child: CircularProgressIndicator());
      return Column(
        children: [
          if (waiting) ...[
            const LinearProgressIndicator(minHeight: 2),
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 4),
              child: MobileText(
                'Showing cached diff · Updating…',
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ),
          ],
          Expanded(
            key: const ValueKey('working-tree-patch-content'),
            child: MobileGitPatchView(
              patch: diff.patch,
              snapshot: diff,
              initialViewport: _viewport,
              onViewportChanged: (viewport) =>
                  _cache.remember(widget.viewportKey, widget.client, viewport),
              truncated: diff.truncated,
              fullContext: diff.fullContext,
              emptyMessage: widget.emptyMessage,
              revalidating: waiting || widget.catalogUpdating,
              editingWorkingFile: _openingEditor,
              showWorkingFileProgress: !_choosingRestoreLine,
              stageWorkingChange: widget.area == .unstaged,
              onStageWorkingChange:
                  !widget.readOnly &&
                      (widget.area == .staged || widget.area == .unstaged) &&
                      widget.client.supportsWorkspaceGitPartialStage
                  ? (anchor, singleLine) =>
                        unawaited(_partialStage(diff, anchor, singleLine))
                  : null,
              onEditWorkingFile:
                  !widget.readOnly &&
                      widget.area != MobileGitDiffArea.staged &&
                      widget.client.supportsWorkspaceTextEdit &&
                      widget.client.supportsCodexWorkspaceFiles
                  ? (target) => unawaited(_edit(diff, target))
                  : null,
              onRestoreWorkingChange:
                  !widget.readOnly &&
                      widget.area == MobileGitDiffArea.unstaged &&
                      widget.client.supportsWorkspaceGitFullContext &&
                      widget.client.supportsWorkspaceTextEdit &&
                      widget.client.supportsCodexWorkspaceFiles
                  ? (anchor, singleLine) => unawaited(
                      _edit(
                        diff,
                        null,
                        restoreAnchor: anchor,
                        singleLine: singleLine,
                      ),
                    )
                  : null,
            ),
          ),
        ],
      );
    },
  );
}
