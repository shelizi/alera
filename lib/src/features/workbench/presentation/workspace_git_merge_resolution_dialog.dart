import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/icons/alera_file_icon.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/design_system/layout/alera_dialog.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_merge_resolution.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_providers.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_service.dart';
import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/workbench/domain/git_merge_conflict_document.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_merge_conflict_models.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:path/path.dart' as p;

part 'workspace_git_merge_resolution_panes.dart';

/// Result returned when the classic merge conflict resolution dialog closes.
enum MergeResolutionOutcome { unresolved, completed, aborted }

enum _MergeViewMode { conflicts, compare, manualEdit }

Future<MergeResolutionOutcome?> showWorkspaceGitMergeResolutionDialog(
  BuildContext context, {
  required String path,
  String? sourceBranch,
  String? targetBranch,
}) => showDialog<MergeResolutionOutcome>(
  context: context,
  barrierDismissible: false,
  builder: (_) => _MergeResolutionDialog(
    path: path,
    sourceBranch: sourceBranch,
    targetBranch: targetBranch,
  ),
);

class const _MergeResolutionDialog({
  required final String path,
  final String? sourceBranch,
  final String? targetBranch,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<_MergeResolutionDialog> createState() =>
      _MergeResolutionDialogState();
}

class _MergeResolutionDialogState extends ConsumerState<_MergeResolutionDialog> {
  final TextEditingController _editorController = TextEditingController();
  final TextEditingController _commitMessageController =
      TextEditingController();

  List<String> _files = const <String>[];
  String? _selectedFile;
  GitMergeConflictPreview? _preview;
  GitMergeConflictDocument? _document;
  GitRepositoryState? _repositoryState;
  bool _mergeInProgress = false;
  _MergeViewMode _viewMode = _MergeViewMode.conflicts;
  bool _manualDirty = false;
  bool _manualHasMarkers = false;
  bool _busy = false;
  bool _generating = false;
  String? _suggestedFile;
  AiAssistMergeSuggestion? _suggestion;
  String? _modelLabel;
  int _generation = 0;
  int _loadToken = 0;
  AiAssistService? _aiService;
  String? _error;
  bool _seededCommitMessage = false;

  @override
  void initState() {
    super.initState();
    _editorController.addListener(_onEditorChanged);
    unawaited(_refresh());
  }

  @override
  void dispose() {
    _loadToken += 1;
    _generation += 1;
    _aiService?.cancel(widget.path, .mergeConflicts);
    _editorController.removeListener(_onEditorChanged);
    _editorController.dispose();
    _commitMessageController.dispose();
    super.dispose();
  }

  void _onEditorChanged() {
    final nextHasMarkers = hasGitConflictMarkers(_editorController.text);
    if (nextHasMarkers != _manualHasMarkers || !_manualDirty) {
      setState(() {
        _manualHasMarkers = nextHasMarkers;
        _manualDirty = true;
      });
    }
  }

  String _defaultMergeCommitMessage(GitRepositoryState? repoState) {
    final fromGit = repoState?.mergeMessage?.trim();
    if (fromGit != null && fromGit.isNotEmpty) {
      return fromGit;
    }
    final source = widget.sourceBranch?.trim();
    final target = widget.targetBranch?.trim() ?? repoState?.branch.trim();
    if (source != null && source.isNotEmpty) {
      if (target != null && target.isNotEmpty && target != 'HEAD') {
        return 'Merge branch \'$source\' into $target';
      }
      return 'Merge $source';
    }
    return '';
  }

  void _syncPreviewState({
    required String? file,
    required GitMergeConflictPreview? preview,
  }) {
    if (file == null || preview == null) {
      _document = null;
      _setEditorText('');
      return;
    }
    if (preview.isBinary || preview.isSpecial || preview.hasDeletedSide) {
      _document = null;
      _setEditorText(preview.worktree ?? preview.ours ?? preview.theirs ?? '');
      _viewMode = _MergeViewMode.compare;
      return;
    }
    final sourceText = preview.worktree;
    if (sourceText != null) {
      final parsed = parseGitMergeConflictDocument(sourceText);
      _document = parsed;
      _setEditorText(sourceText);
      if (parsed.hasHunks && !parsed.hasUnparseableMarkers) {
        _viewMode = _MergeViewMode.conflicts;
      } else {
        _viewMode = _MergeViewMode.manualEdit;
      }
      return;
    }
    _document = null;
    _setEditorText(preview.ours ?? preview.theirs ?? '');
    _viewMode = _MergeViewMode.compare;
  }

  void _setEditorText(String text) {
    _editorController.removeListener(_onEditorChanged);
    _editorController.text = text;
    _editorController.selection = TextSelection.collapsed(offset: text.length);
    _manualDirty = false;
    _manualHasMarkers = hasGitConflictMarkers(text);
    _editorController.addListener(_onEditorChanged);
  }

  Future<void> _refresh() async {
    final token = ++_loadToken;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final backend = ref.read(gitBackendProvider);
      final inProgress = await backend.mergeInProgress(widget.path);
      final nextFiles = inProgress
          ? await backend.mergeConflictedPaths(widget.path)
          : const <String>[];
      GitRepositoryState? repoState;
      try {
        repoState = await backend.repositoryState(widget.path);
      } on Object {
        // Keep conflict resolution usable even if summary metadata fails.
      }
      final file = nextFiles.contains(_selectedFile)
          ? _selectedFile
          : nextFiles.firstOrNull;
      final result = file == null
          ? null
          : await backend.mergeConflictPreview(
              path: widget.path,
              filePath: file,
            );
      if (!mounted || token != _loadToken) {
        return;
      }
      setState(() {
        _mergeInProgress = inProgress;
        _repositoryState = repoState;
        _files = nextFiles;
        final previewChanged = _selectedFile != file || _preview != result;
        _selectedFile = file;
        if (_suggestedFile != file || previewChanged) {
          _suggestion = null;
        }
        _preview = result;
        if (previewChanged || _document == null) {
          _syncPreviewState(file: file, preview: result);
        }
        if (inProgress && !_seededCommitMessage) {
          final seed = _defaultMergeCommitMessage(repoState);
          if (seed.isNotEmpty && _commitMessageController.text.trim().isEmpty) {
            _commitMessageController.text = seed;
            _seededCommitMessage = true;
          }
        }
        _error = null;
      });
    } catch (error) {
      if (mounted && token == _loadToken) {
        setState(() => _error = error.toString());
      }
    } finally {
      if (mounted && token == _loadToken) {
        setState(() => _busy = false);
      }
    }
  }

  Future<void> _pickFile(String file) async {
    if (_busy || file == _selectedFile) {
      return;
    }
    final token = ++_loadToken;
    setState(() {
      _selectedFile = file;
      _suggestion = null;
      _busy = true;
      _error = null;
    });
    try {
      final result = await ref
          .read(gitBackendProvider)
          .mergeConflictPreview(path: widget.path, filePath: file);
      if (!mounted || token != _loadToken) {
        return;
      }
      setState(() {
        _preview = result;
        _syncPreviewState(file: file, preview: result);
      });
    } catch (error) {
      if (mounted && token == _loadToken) {
        setState(() => _error = error.toString());
      }
    } finally {
      if (mounted && token == _loadToken) {
        setState(() => _busy = false);
      }
    }
  }

  Future<void> _acceptWholeFile(bool ours) async {
    final file = _selectedFile;
    if (file == null || _busy || _generating) {
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await ref
          .read(gitBackendProvider)
          .resolveMergeConflict(
            path: widget.path,
            filePath: file,
            ours: ours,
          );
      if (!mounted) {
        return;
      }
      AleraToast.show(context, message: 'File resolved', tone: .success);
      await _refresh();
    } catch (error) {
      if (mounted) {
        setState(() {
          _error = error.toString();
          _busy = false;
        });
      }
    }
  }

  Future<void> _saveResolvedContent(String content) async {
    final file = _selectedFile;
    if (file == null || _busy || _generating) {
      return;
    }
    if (hasGitConflictMarkers(content)) {
      setState(() => _error = 'Conflict markers are still present in the editor.');
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await ref
          .read(gitBackendProvider)
          .resolveMergeConflictContent(
            path: widget.path,
            filePath: file,
            content: content,
          );
      if (!mounted) {
        return;
      }
      AleraToast.show(context, message: 'File resolved', tone: .success);
      await _refresh();
    } catch (error) {
      if (mounted) {
        setState(() {
          _error = error.toString();
          _busy = false;
        });
      }
    }
  }

  void _resolveHunk(int index, MergeHunkChoice? choice) {
    final current = _document;
    if (current == null) {
      return;
    }
    final next = current.resolveHunk(index, choice);
    setState(() {
      _document = next;
      _error = null;
      _setEditorText(next.buildDraftText());
    });
  }

  void _resolveAllHunks(MergeHunkChoice choice) {
    final current = _document;
    if (current == null) {
      return;
    }
    final next = current.resolveAll(choice);
    setState(() {
      _document = next;
      _error = null;
      _setEditorText(next.buildDraftText());
    });
  }

  void _switchViewMode(_MergeViewMode mode) {
    if (mode == _viewMode) {
      return;
    }
    setState(() {
      _viewMode = mode;
      _error = null;
    });
  }

  Future<void> _generateSuggestion() async {
    final file = _selectedFile;
    final snapshot = _preview;
    final settings = ref.read(settingsControllerProvider).aiAssist;
    if (_generating ||
        _busy ||
        !settings.enabled ||
        file == null ||
        snapshot == null ||
        snapshot.isBinary ||
        snapshot.isSpecial) {
      return;
    }
    final AiAssistService service =
        _aiService ?? ref.read<AiAssistService>(aiAssistServiceProvider);
    _aiService = service;
    final token = ++_generation;
    setState(() {
      _generating = true;
      _suggestion = null;
      _error = null;
    });
    try {
      final output = await service.generate(
        AiAssistRequest(
          operation: .mergeConflicts,
          workspacePath: widget.path,
          settings: settings,
          mergeConflict: AiAssistMergeConflictContext(
            filePath: file,
            base: snapshot.base,
            ours: snapshot.ours,
            theirs: snapshot.theirs,
          ),
        ),
      );
      if (!mounted ||
          token != _generation ||
          _selectedFile != file ||
          _preview != snapshot) {
        return;
      }
      final parsed = parseMergeConflictsSuggestion(output.text);
      setState(() {
        _suggestion = parsed;
        _suggestedFile = file;
        _modelLabel = output.agentLabel;
      });
    } catch (error) {
      if (mounted && token == _generation) {
        setState(() => _error = error.toString());
      }
    } finally {
      if (mounted && token == _generation) {
        setState(() => _generating = false);
      }
    }
  }

  void _cancelSuggestion() {
    _generation += 1;
    _aiService?.cancel(widget.path, .mergeConflicts);
    setState(() => _generating = false);
  }

  void _applySuggestionToEditor() {
    final current = _suggestion;
    if (current == null || _suggestedFile != _selectedFile) {
      return;
    }
    setState(() {
      _setEditorText(current.merged);
      _viewMode = _MergeViewMode.manualEdit;
      _error = null;
    });
    AleraToast.show(
      context,
      message:
          'AI suggestion loaded into Manual Edit. Review and save to resolve.',
      tone: .info,
    );
  }

  Future<void> _reviewSuggestion() async {
    final current = _suggestion;
    if (current == null || _suggestedFile != _selectedFile) {
      return;
    }
    final applied = await _showAiMergeReviewDialog(
      context,
      suggestion: current,
      modelLabel: _modelLabel,
    );
    if (applied == true && mounted) {
      _applySuggestionToEditor();
    }
  }

  Future<void> _abortMerge() async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => const AleraConfirmDialog(
        title: 'Abort Merge?',
        message: 'Aborting restores the repository to its pre-merge state.',
        confirmLabel: 'Abort Merge',
        destructive: true,
      ),
    );
    if (confirmed != true || !mounted) {
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await ref.read(gitBackendProvider).abortMergeInProgress(widget.path);
      if (!mounted) {
        return;
      }
      AleraToast.show(context, message: 'Merge aborted', tone: .info);
      Navigator.of(context).pop(MergeResolutionOutcome.aborted);
    } catch (error) {
      if (mounted) {
        setState(() {
          _error = error.toString();
          _busy = false;
        });
      }
    }
  }

  Future<void> _completeMerge() async {
    if (_busy || _files.isNotEmpty || !_mergeInProgress) {
      return;
    }
    final message = _commitMessageController.text.trim();
    if (message.isEmpty) {
      setState(() => _error = 'Commit message is required to complete the merge.');
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await ref
          .read(gitBackendProvider)
          .commit(path: widget.path, message: message);
      if (!mounted) {
        return;
      }
      AleraToast.show(context, message: 'Merge completed', tone: .success);
      Navigator.of(context).pop(MergeResolutionOutcome.completed);
    } catch (error) {
      if (mounted) {
        setState(() {
          _error = error.toString();
          _busy = false;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final aiEnabled = ref.watch(
      settingsControllerProvider.select((settings) => settings.aiAssist.enabled),
    );
    final size = MediaQuery.sizeOf(context);
    final width = (size.width - AleraTokens.space48).clamp(640.0, 1120.0);
    final height = (size.height - AleraTokens.space48).clamp(440.0, 740.0);
    final branchLabel = _branchBadgeText();
    return AleraDialog(
      maxWidth: width,
      maxHeight: height,
      child: SizedBox(
        width: width,
        height: height,
        child: Column(
          crossAxisAlignment: .stretch,
          children: <Widget>[
            _buildHeader(context, branchLabel),
            const Divider(height: AleraTokens.dividerExtent, color: AleraTokens.borderSubtle),
            if (_busy || _generating)
              const LinearProgressIndicator(
                minHeight: 2,
                color: AleraTokens.warning,
                backgroundColor: AleraTokens.surfaceVariant,
              ),
            if (_error case final error?) _MergeErrorStrip(message: error),
            Expanded(
              child: Row(
                children: <Widget>[
                  SizedBox(
                    width: AleraTokens.masterDetailDefaultWidth,
                    child: _MergeFileRail(
                      files: _files,
                      selectedFile: _selectedFile,
                      busy: _busy,
                      onSelect: _pickFile,
                    ),
                  ),
                  const VerticalDivider(
                    width: AleraTokens.dividerExtent,
                    color: AleraTokens.borderSubtle,
                  ),
                  Expanded(
                    child: _buildDetailPane(context, aiEnabled: aiEnabled),
                  ),
                ],
              ),
            ),
            const Divider(height: AleraTokens.dividerExtent, color: AleraTokens.borderSubtle),
            _buildFooter(context),
          ],
        ),
      ),
    );
  }

  String? _branchBadgeText() {
    final source = widget.sourceBranch?.trim();
    final target = widget.targetBranch?.trim() ?? _repositoryState?.branch.trim();
    if (source != null && source.isNotEmpty && target != null && target.isNotEmpty && target != 'HEAD') {
      return '$source -> $target';
    }
    if (target != null && target.isNotEmpty && target != 'HEAD') {
      return target;
    }
    return null;
  }

  Widget _buildHeader(BuildContext context, String? branchLabel) {
    final theme = Theme.of(context);
    final countLabel = _files.isEmpty
        ? context.tr('All Conflicts Resolved')
        : context.trTemplate('{count} Unresolved', {
            'count': _files.length.toString(),
          });
    final badgeColor = _files.isEmpty ? AleraTokens.success : AleraTokens.warning;
    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space16,
        vertical: AleraTokens.space12,
      ),
      child: Row(
        children: <Widget>[
          const Icon(
            AleraIcons.gitMerge,
            size: AleraTokens.iconXl,
            color: AleraTokens.warning,
          ),
          const SizedBox(width: AleraTokens.space8),
          Text(
            context.tr('Resolve Merge Conflicts'),
            style: theme.textTheme.titleMedium?.copyWith(
              color: AleraTokens.foreground,
            ),
          ),
          if (branchLabel != null) ...<Widget>[
            const SizedBox(width: AleraTokens.space12),
            Flexible(
              child: _MergePill(
                label: branchLabel,
                color: AleraTokens.foregroundMuted,
                mono: true,
              ),
            ),
          ],
          const SizedBox(width: AleraTokens.space8),
          _MergePill(label: countLabel, color: badgeColor),
          const Spacer(),
          AleraIconButton(
            tooltip: 'Refresh',
            icon: AleraIcons.gitRefresh,
            onPressed: _busy ? null : _refresh,
          ),
          const SizedBox(width: AleraTokens.space4),
          AleraIconButton(
            tooltip: 'Close',
            icon: AleraIcons.close,
            onPressed: _busy
                ? null
                : () => Navigator.of(context).pop(MergeResolutionOutcome.unresolved),
          ),
        ],
      ),
    );
  }

  Widget _buildFooter(BuildContext context) {
    final canComplete = !_busy && _files.isEmpty && _mergeInProgress;
    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space16,
        vertical: AleraTokens.space12,
      ),
      child: Row(
        children: <Widget>[
          if (_mergeInProgress)
            TextButton(
              onPressed: _busy ? null : _abortMerge,
              style: TextButton.styleFrom(foregroundColor: AleraTokens.error),
              child: Text(context.tr('Abort Merge')),
            ),
          const Spacer(),
          TextButton(
            onPressed: _busy
                ? null
                : () => Navigator.of(context).pop(MergeResolutionOutcome.unresolved),
            child: Text(
              context.tr(_files.isEmpty && !_mergeInProgress ? 'Done' : 'Close'),
            ),
          ),
          if (canComplete) ...<Widget>[
            const SizedBox(width: AleraTokens.space8),
            FilledButton.icon(
              key: const ValueKey<String>('merge-complete-button'),
              onPressed: _completeMerge,
              icon: const Icon(AleraIcons.check, size: AleraTokens.iconLg),
              label: Text(context.tr('Complete Merge')),
            ),
          ],
        ],
      ),
    );
  }
}
