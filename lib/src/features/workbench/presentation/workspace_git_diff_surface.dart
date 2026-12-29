import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/providers.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/icons/alera_file_icon.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_errors.dart';
import 'package:alera/src/features/code_review/application/code_review_provider.dart';
import 'package:alera/src/features/code_review/presentation/code_review_dialog.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/language_intelligence/application/language_provider_registry.dart';
import 'package:alera/src/features/keyboard/domain/key_chord.dart';
import 'package:alera/src/features/external_editor/domain/external_editor_launcher.dart';
import 'package:alera/src/features/reading_diff/application/reading_diff_providers.dart';
import 'package:alera/src/features/reading_diff/application/reading_diff_generation_progress.dart';
import 'package:alera/src/features/reading_diff/application/reading_diff_service.dart';
import 'package:alera/src/features/reading_diff/domain/reading_diff_models.dart';
import 'package:alera/src/features/reading_diff/presentation/reading_diff_confirmation_dialog.dart';
import 'package:alera/src/features/reading_diff/presentation/reading_diff_failure_view.dart';
import 'package:alera/src/features/reading_diff/presentation/reading_diff_generation_progress_view.dart';
import 'package:alera/src/features/reading_diff/presentation/reading_diff_view.dart';
import 'package:alera/src/features/settings/domain/editor_syntax_theme_catalog.dart';
import 'package:alera/src/features/workbench/application/workspace_file_open_coordinator_provider.dart';
import 'package:alera/src/features/workbench/application/workspace_git_branch_compare_cache.dart';
import 'package:alera/src/features/workbench/application/workspace_git_diff_blob_reader.dart';
import 'package:alera/src/features/workbench/application/workspace_git_diff_page_reader.dart';
import 'package:alera/src/features/workbench/application/mcp_git_diff_snapshot.dart';
import 'package:alera/src/features/workbench/application/workspace_text_encoding.dart';
import 'package:alera/src/features/workbench/application/workspace_file_preview_kind.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/presentation/terminal_path_drop.dart';
import 'package:alera/src/features/workbench/presentation/workspace_editor_surface.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_diff_image_row.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_diff_pdf_preview.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_review_scope.dart';
import 'package:alera/src/features/workbench/presentation/workspace_native_document_preview.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:alera/src/shared/infra/git/git_backend.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter/services.dart';
import 'package:scroll_to_index/scroll_to_index.dart';
import 'package:code_forge/code_forge.dart' as code_forge;
import 'package:code_forge/code_forge/syntax_highlighter.dart'
    as code_forge_syntax;

part 'workspace_git_diff_surface_rows.dart';
part 'workspace_git_diff_surface_navigation.dart';
part 'workspace_git_diff_surface_editable_list.dart';
part 'workspace_git_diff_surface_bar.dart';
part 'workspace_git_diff_surface_loading.dart';
part 'workspace_git_diff_surface_syntax.dart';
part 'workspace_git_diff_surface_full_file.dart';
part 'workspace_git_diff_surface_side_by_side.dart';
part 'workspace_git_diff_surface_intraline.dart';
part 'workspace_git_diff_surface_editable.dart';

class const WorkspaceGitDiffSurface({
  super.key,
  required final Workspace workspace,
  required final WorkspaceTabRecord tab,
  final WorkspaceGitBranchCompareCache? branchCompareCache,
  final GitCommitCompareResult? branchComparison,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceGitDiffSurface> createState() =>
      _WorkspaceGitDiffSurfaceState();
}

class _WorkspaceGitDiffSurfaceState
    extends ConsumerState<WorkspaceGitDiffSurface> {
  Future<GitDiffResult>? _future;
  GitDiffResult? _loadedResult;
  late final McpGitDiffRegistry _mcpDiffRegistry;
  bool _mcpDiffReady = false;
  String? _branchCompareExistingWorkingTreePath;
  Map<GitDiffFile, _FullFileContents> _fullFileContents =
      const <GitDiffFile, _FullFileContents>{};
  ReadingDiffResult? _readingDiffResult;
  Uint8List? _readingDiffOriginalSnapshot;
  bool _showReadingDiff = false;
  bool _readingDiffBusy = false;
  ReadingDiffGenerationProgress? _readingDiffProgress;
  String? _readingDiffError;
  String? _readingDiffAgentLabel;
  String? _readingDiffModel;
  ReadingDiffRequest? _activeReadingDiffRequest;
  Completer<void>? _readingDiffCompletion;
  bool _readingDiffCancelRequested = false;
  int _readingDiffGeneration = 0;
  int _diffLoadGeneration = 0;
  int _selectionRevision = 0;
  final _DiffChangeNavigator _changeNavigator = _DiffChangeNavigator();
  GitDiffContentMode? _overrideContentMode;
  GitDiffPresentationMode? _overridePresentationMode;
  bool? _overrideWordWrap;
  WorkspaceTextEncodingSelection _encodingSelection =
      WorkspaceTextEncodingSelection.auto;
  GitDiffWhitespaceMode _whitespaceMode = GitDiffWhitespaceMode.normal;
  int _encodingGeneration = 0;
  final Map<String, _EditableWorkingTreeDocument> _editableDocuments =
      <String, _EditableWorkingTreeDocument>{};
  final Map<String, _DiffSyntaxStyle> _diffSyntaxStyles =
      <String, _DiffSyntaxStyle>{};
  final Set<String> _fullFilePreviewLimitedPaths = <String>{};
  late final ReadingDiffService _readingDiffService;

  GitDiffContentMode get _effectiveContentMode {
    return _overrideContentMode ??
        ref.watch(
          workbenchControllerProvider.select(
            (state) => state.viewPrefs.gitDiffContentMode,
          ),
        );
  }

  GitDiffPresentationMode get _effectivePresentationMode {
    return _overridePresentationMode ??
        ref.watch(
          workbenchControllerProvider.select(
            (state) => state.viewPrefs.gitDiffPresentationMode,
          ),
        );
  }

  bool get _effectiveWordWrap =>
      _overrideWordWrap ??
      ref.watch(
        workbenchControllerProvider.select(
          (state) => state.viewPrefs.gitDiffWordWrap,
        ),
      );

  void _toggleWordWrap() {
    final next = !_effectiveWordWrap;
    setState(() => _overrideWordWrap = next);
    try {
      ref.read(workbenchControllerProvider.notifier).setGitDiffWordWrap(next);
    } catch (_) {
      // Keep the switch usable in lightweight widget test harnesses.
    }
  }

  void _toggleContentMode() {
    final next = _effectiveContentMode == GitDiffContentMode.fullFile
        ? GitDiffContentMode.diffOnly
        : GitDiffContentMode.fullFile;
    setState(() {
      _overrideContentMode = next;
    });
    try {
      ref
          .read(workbenchControllerProvider.notifier)
          .setGitDiffContentMode(next);
    } catch (_) {
      // In minimal test harnesses workbenchControllerProvider.notifier might not be wired.
    }
    if (next == GitDiffContentMode.fullFile && _loadedResult != null) {
      _load(preserveEditableDocuments: true, preserveReadingDiff: true);
    }
  }

  void _togglePresentationMode() {
    final next =
        _effectivePresentationMode == GitDiffPresentationMode.sideBySide
        ? GitDiffPresentationMode.unified
        : GitDiffPresentationMode.sideBySide;
    setState(() {
      _overridePresentationMode = next;
    });
    try {
      ref
          .read(workbenchControllerProvider.notifier)
          .setGitDiffPresentationMode(next);
    } catch (_) {
      // In minimal test harnesses workbenchControllerProvider.notifier might not be wired.
    }
  }

  void _changeWhitespaceMode(GitDiffWhitespaceMode mode) {
    if (_whitespaceMode == mode) return;
    setState(() {
      _whitespaceMode = mode;
    });
    try {
      ref
          .read(workbenchControllerProvider.notifier)
          .setGitDiffWhitespaceMode(mode.name);
    } catch (_) {
      // Minimal test harnesses might not provide the workbench controller.
    }
    _load(preserveEditableDocuments: true);
  }

  GitDiffWhitespaceMode _decodeWhitespaceMode(String value) {
    return GitDiffWhitespaceMode.values.firstWhere(
      (mode) => mode.name == value,
      orElse: () => GitDiffWhitespaceMode.normal,
    );
  }

  GitDiffWhitespaceMode _persistedWhitespaceMode() {
    try {
      final value = ref
          .read(workbenchControllerProvider)
          .viewPrefs
          .gitDiffWhitespaceMode;
      return _decodeWhitespaceMode(value);
    } catch (_) {
      return GitDiffWhitespaceMode.normal;
    }
  }

  bool get _reviewing => WorkspaceGitReviewScope.maybeOf(context) != null;

  void _updateDiffState(VoidCallback update) => setState(update);

  @override
  void initState() {
    super.initState();
    _readingDiffService = ref.read(readingDiffServiceProvider);
    _mcpDiffRegistry = ref.read(mcpGitDiffRegistryProvider);
    _mcpDiffRegistry.register(
      widget.workspace.id,
      widget.tab.id,
      this,
      _mcpDiffSnapshot,
    );
    _whitespaceMode = _persistedWhitespaceMode();
    ref.listenManual<String>(
      workbenchControllerProvider.select(
        (state) => state.viewPrefs.gitDiffWhitespaceMode,
      ),
      (previous, next) {
        if (previous == next) return;
        final mode = _decodeWhitespaceMode(next);
        if (!mounted || mode == _whitespaceMode) return;
        setState(() => _whitespaceMode = mode);
        _load(preserveEditableDocuments: true);
      },
    );
    _load();
  }

  @override
  void didUpdateWidget(covariant WorkspaceGitDiffSurface oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.workspace.id != widget.workspace.id ||
        oldWidget.tab.id != widget.tab.id) {
      _mcpDiffRegistry.unregister(
        oldWidget.workspace.id,
        oldWidget.tab.id,
        this,
      );
      _mcpDiffRegistry.register(
        widget.workspace.id,
        widget.tab.id,
        this,
        _mcpDiffSnapshot,
      );
      _mcpDiffReady = false;
    }
    if (oldWidget.workspace.id != widget.workspace.id ||
        oldWidget.workspace.path != widget.workspace.path ||
        oldWidget.tab.id != widget.tab.id ||
        _diffSelectionChanged(oldWidget.tab, widget.tab)) {
      _selectionRevision += 1;
      _changeNavigator.reset();
      _load();
    }
  }

  String? _mcpDiffSnapshot() {
    if (!mounted) return null;
    final loaded = _mcpDiffReady ? _loadedResult : null;
    final comparison = widget.branchComparison;
    final cache = widget.branchCompareCache;
    if (comparison != null && cache != null) {
      final parent = comparison.summary.parentOid;
      final head = comparison.summary.commitOid;
      if (head != widget.tab.gitDiffCommitOid ||
          parent != widget.tab.gitDiffParentOid ||
          comparison.summary.status != GitCommitCompareStatus.ready) {
        return null;
      }
      final scope = _sourceControlScope;
      if (widget.tab.gitDiffScope == WorkspaceGitDiffScope.all) {
        return loaded == null ? null : projectMcpGitDiff(loaded);
      }
      final resident = cache.residentDiffs(
        path: scope.path,
        commitOid: head,
        parentOid: parent,
        whitespaceMode: _whitespaceMode,
      );
      if (resident == null) return null;
      return projectMcpBranchDiff(
        comparison: comparison,
        resident: resident,
        selectedKey: (
          scope.toSourceRelativePath(widget.tab.filePath),
          scope.toSourceRelativePath(widget.tab.gitDiffOldPath),
        ),
        selected: loaded,
      );
    }
    if (loaded == null) return null;
    return projectMcpGitDiff(loaded);
  }

  bool _diffSelectionChanged(
    WorkspaceTabRecord previous,
    WorkspaceTabRecord current,
  ) {
    return previous.kind != current.kind ||
        previous.filePath != current.filePath ||
        previous.gitDiffOldPath != current.gitDiffOldPath ||
        previous.gitDiffRoot != current.gitDiffRoot ||
        previous.gitDiffScope != current.gitDiffScope ||
        previous.gitDiffArea != current.gitDiffArea ||
        previous.gitDiffSource != current.gitDiffSource ||
        previous.gitDiffCommitOid != current.gitDiffCommitOid ||
        previous.gitDiffParentOid != current.gitDiffParentOid ||
        previous.gitDiffCompareRef != current.gitDiffCompareRef ||
        previous.gitDiffPullRequestNumber != current.gitDiffPullRequestNumber ||
        previous.gitDiffHostedReviewRetentionId !=
            current.gitDiffHostedReviewRetentionId;
  }

  @override
  void dispose() {
    _mcpDiffRegistry.unregister(widget.workspace.id, widget.tab.id, this);
    final activeRequest = _activeReadingDiffRequest;
    if (activeRequest != null) {
      _readingDiffService.cancel(activeRequest);
    }
    _editableDocuments.clear();
    for (final syntax in _diffSyntaxStyles.values) {
      syntax.dispose();
    }
    _diffSyntaxStyles.clear();
    _changeNavigator.dispose();
    super.dispose();
  }

  _DiffSyntaxStyle _diffSyntaxStyleForPath({
    required String filePath,
    required String themeName,
    required LanguageExtensionRegistry registry,
  }) {
    final languageId = workspaceEditorSyntaxLanguageIdForPath(
      filePath: filePath,
      registry: registry,
    );
    final cacheKey = '$themeName\u0000$languageId\u0000$filePath';
    return _diffSyntaxStyles.putIfAbsent(
      cacheKey,
      () => _DiffSyntaxStyle.forPath(
        filePath: filePath,
        themeName: themeName,
        registry: registry,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final filePath = widget.tab.filePath;
    final contentMode = _effectiveContentMode;
    final presentationMode = _effectivePresentationMode;
    final wordWrap = _effectiveWordWrap;
    final aiAssistEnabled = ref.watch(
      settingsControllerProvider.select(
        (settings) => settings.aiAssist.enabled,
      ),
    );
    final editorThemeName = ref.watch(
      settingsControllerProvider.select(
        (settings) => settings.editor.themeName,
      ),
    );
    final languageRegistry = ref.watch(languageExtensionRegistryProvider);
    return DecoratedBox(
      decoration: const BoxDecoration(color: AleraTokens.bg),
      child: Column(
        crossAxisAlignment: .stretch,
        children: <Widget>[
          _GitDiffBar(
            navigation: _changeNavigator,
            title: widget.tab.title,
            filePath: filePath,
            contentMode: contentMode,
            onToggleContentMode: _toggleContentMode,
            presentationMode: presentationMode,
            onTogglePresentationMode: _togglePresentationMode,
            wordWrap: wordWrap,
            onToggleWordWrap: _toggleWordWrap,
            encodingSelection: _encodingSelection,
            detectedEncoding: _detectedDiffEncoding,
            onEncodingSelected: (selection) =>
                unawaited(_changeDiffEncoding(selection)),
            whitespaceMode: _whitespaceMode,
            onWhitespaceModeSelected: _changeWhitespaceMode,
            onRefresh: _load,
            onOpenFile: _canOpenFile ? () => unawaited(_openFile()) : null,
            aiAssistEnabled: aiAssistEnabled && !_isFileRevisionDiff,
            onCodeReview:
                aiAssistEnabled &&
                    !_reviewing &&
                    _isCommitBackedDiff &&
                    _loadedResult?.files.isNotEmpty == true &&
                    widget.tab.gitDiffCommitOid != null
                ? () => unawaited(_openCodeReview())
                : null,
            readingDiffReady:
                !_isFileRevisionDiff && _readingDiffResult != null,
            showingReadingDiff: !_isFileRevisionDiff && _showReadingDiff,
            readingDiffBusy: !_isFileRevisionDiff && _readingDiffBusy,
            onGenerateReadingDiff:
                !_isFileRevisionDiff && _loadedResult?.files.isNotEmpty == true
                ? () => unawaited(_generateReadingDiff())
                : null,
            onRegenerateReadingDiff:
                !_isFileRevisionDiff && _loadedResult?.files.isNotEmpty == true
                ? () => unawaited(_generateReadingDiff(ignoreCache: true))
                : null,
            onCancelReadingDiff: _isFileRevisionDiff
                ? null
                : _cancelReadingDiff,
            onToggleReadingDiff:
                _isFileRevisionDiff || _readingDiffResult == null
                ? null
                : () => setState(() {
                    _showReadingDiff = !_showReadingDiff;
                  }),
          ),
          const Divider(height: 1, color: AleraTokens.borderSubtle),
          if (_readingDiffProgress case final progress?) ...<Widget>[
            ReadingDiffGenerationProgressView(
              progress: progress,
              agentLabel: _readingDiffAgentLabel,
              model: _readingDiffModel,
            ),
            const Divider(height: 1, color: AleraTokens.borderSubtle),
          ],
          if (_readingDiffError case final error?) ...<Widget>[
            ReadingDiffFailureView(
              message: error,
              onDismiss: () => setState(() => _readingDiffError = null),
            ),
            const Divider(height: 1, color: AleraTokens.borderSubtle),
          ],
          Expanded(
            child: _showReadingDiff && _readingDiffResult != null
                ? ReadingDiffView(result: _readingDiffResult!)
                : FutureBuilder<GitDiffResult>(
                    // FutureBuilder retains the previous snapshot while the
                    // next file's asynchronous diff is still pending.
                    key: ValueKey<int>(_diffLoadGeneration),
                    future: _future,
                    builder: (context, snapshot) {
                      final result = _loadedResult ?? snapshot.data;
                      if (snapshot.connectionState != ConnectionState.done &&
                          result == null) {
                        return const Center(child: CircularProgressIndicator());
                      }
                      if (snapshot.hasError && result == null) {
                        return const _DiffMessage(
                          message: 'Could not load diff.',
                        );
                      }
                      if (result == null &&
                          _readingDiffOriginalSnapshot != null) {
                        return ReadingDiffText(
                          diff: _readingDiffOriginalSnapshot!,
                          failureLabel: 'original diff snapshot',
                        );
                      }
                      if (result == null || result.files.isEmpty) {
                        final review = WorkspaceGitReviewScope.maybeOf(context);
                        return review != null && !_isCommitBackedDiff
                            ? Center(child: review.unchanged)
                            : const _DiffMessage(message: 'No diff available.');
                      }
                      final isCommitDiff = _isCommitBackedDiff;
                      final singleBinaryPreview = _buildSingleBinaryPreview(
                        result: result,
                        isCommitDiff: isCommitDiff,
                      );
                      if (singleBinaryPreview != null) {
                        return singleBinaryPreview;
                      }
                      return _DiffFileList(
                        navigation: _changeNavigator,
                        result: result,
                        fullFileContents: _fullFileContents,
                        fullFilePreviewLimitedPaths:
                            _fullFilePreviewLimitedPaths,
                        editableDocuments: _editableDocuments,
                        onEditableChanged: _editWorkingTreeDocument,
                        onEditableSave: (file) =>
                            unawaited(_saveWorkingTreeDocument(file)),
                        sourcePath: _sourceControlScope.path,
                        branchCompareCache: widget.branchCompareCache,
                        sourceLabel: _diffSourceLabel,
                        commitOid: isCommitDiff
                            ? widget.tab.gitDiffCommitOid
                            : null,
                        parentOid: isCommitDiff
                            ? widget.tab.gitDiffParentOid
                            : null,
                        contentMode: contentMode,
                        presentationMode: presentationMode,
                        wordWrap: wordWrap,
                        whitespaceMode: _whitespaceMode,
                        scrollStorageId:
                            'git-diff:${widget.workspace.id}:${widget.tab.id}:${filePath ?? '*'}:$_selectionRevision',
                        syntaxForPath: (path) => _diffSyntaxStyleForPath(
                          filePath: path,
                          themeName: editorThemeName,
                          registry: languageRegistry,
                        ),
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }

  Widget? _buildSingleBinaryPreview({
    required GitDiffResult result,
    required bool isCommitDiff,
  }) {
    if (result.files.length != 1) return null;
    final file = result.files.single;
    if ((!file.isBinary && !file.isLarge) ||
        isWorkspaceImageFilePath(file.path)) {
      return null;
    }
    final fallbackMessage = file.isLarge && !file.isBinary
        ? 'Large untracked file diff is not shown.'
        : 'Binary file diff is not shown.';
    final workspaceRelativePath = _sourceControlScope.toWorkspaceRelativePath(
      file.path,
    );
    final canOpenLocalFile =
        !isCommitDiff &&
        file.status != GitChangeStatus.deleted &&
        workspaceRelativePath != null;
    final openWithDefaultApp = canOpenLocalFile
        ? () => unawaited(_openWithDefaultApplication(workspaceRelativePath))
        : null;

    if (isWorkspacePdfFilePath(file.path)) {
      return Column(
        crossAxisAlignment: .stretch,
        children: <Widget>[
          _FileHeaderRow(file, sourceLabel: _diffSourceLabel).build(context),
          Expanded(
            child: WorkspaceGitDiffPdfPreview(
              file: file,
              sourcePath: _sourceControlScope.path,
              workspacePath: widget.workspace.path,
              workspaceRelativePath: workspaceRelativePath,
              commitOid: isCommitDiff ? widget.tab.gitDiffCommitOid : null,
              parentOid: isCommitDiff ? widget.tab.gitDiffParentOid : null,
              branchCompareCache: widget.branchCompareCache,
              onOpenWithDefaultApplication: openWithDefaultApp,
              fallback: _DiffBanner(message: fallbackMessage),
            ),
          ),
        ],
      );
    }

    if (canOpenLocalFile &&
        workspaceGitDiffNativePreviewDocumentPath(file.path)) {
      return Column(
        crossAxisAlignment: .stretch,
        children: <Widget>[
          _FileHeaderRow(file, sourceLabel: _diffSourceLabel).build(context),
          Expanded(
            child: WorkspaceNativeDocumentPreview(
              key: ValueKey<(String, String)>((
                widget.workspace.path,
                workspaceRelativePath,
              )),
              root: widget.workspace.path,
              relativePath: workspaceRelativePath,
              onOpenWithDefaultApplication: openWithDefaultApp!,
              fallback: _DiffBanner(message: fallbackMessage),
            ),
          ),
        ],
      );
    }

    return null;
  }

  Future<void> _openWithDefaultApplication(String relativePath) async {
    try {
      await ref
          .read(workspaceFolderOpenerProvider)
          .openWithDefaultApplication(
            terminalAbsolutePath(
              rootPath: widget.workspace.path,
              relativePath: relativePath,
            ),
          );
    } catch (_) {
      // Best-effort external launch from diff preview fallback.
    }
  }

  bool get _canOpenFile {
    if (_reviewing) return false;
    if (_isCommitBackedDiff && widget.branchCompareCache == null) {
      return false;
    }
    final file = _openableDiffFile;
    if (file == null) return false;
    if (widget.branchCompareCache == null) return true;
    final relativePath = _sourceControlScope.toWorkspaceRelativePath(file.path);
    return relativePath != null &&
        _branchCompareExistingWorkingTreePath == relativePath;
  }

  GitDiffFile? get _openableDiffFile {
    final scope = widget.tab.gitDiffScope;
    if (widget.tab.filePath == null || scope == WorkspaceGitDiffScope.all) {
      return null;
    }
    final result = _loadedResult;
    if (result == null || result.files.isEmpty) {
      return null;
    }
    for (final file in result.files) {
      if (_isOpenableDiffFile(file)) {
        return file;
      }
    }
    return null;
  }

  bool _isOpenableDiffFile(GitDiffFile file) {
    if (file.isGitlink ||
        (file.status == GitChangeStatus.deleted &&
            widget.branchCompareCache == null)) {
      return false;
    }
    if (file.status == GitChangeStatus.renamed && file.oldPath == file.path) {
      return false;
    }
    return true;
  }

  String _activeResponseLocaleTag() {
    final l10n = context.aleraLocalizations;
    if (l10n.isTraditionalChinese) return 'zh-TW';
    if (l10n.isSimplifiedChinese) return 'zh-CN';
    if (l10n.isJapanese) return 'ja';
    return 'en';
  }

  ReadingDiffRequest _readingDiffRequest({bool ignoreCache = false}) {
    final scope = widget.tab.gitDiffScope;
    final sourceControlScope = _sourceControlScope;
    final sourceFilePath = sourceControlScope.toSourceRelativePath(
      widget.tab.filePath,
    );
    final sourceOldPath = sourceControlScope.toSourceRelativePath(
      widget.tab.gitDiffOldPath,
    );
    return ReadingDiffRequest(
      workspacePath: sourceControlScope.path,
      settings: ref.read(settingsControllerProvider).aiAssist,
      filePath: scope == WorkspaceGitDiffScope.all ? null : sourceFilePath,
      oldPath: scope == WorkspaceGitDiffScope.all ? null : sourceOldPath,
      area: scope == WorkspaceGitDiffScope.file ? widget.tab.gitDiffArea : null,
      commitOid: _isCommitBackedDiff ? widget.tab.gitDiffCommitOid : null,
      parentOid: _isCommitBackedDiff ? widget.tab.gitDiffParentOid : null,
      responseLocale: _activeResponseLocaleTag(),
      ignoreCache: ignoreCache,
    );
  }

  Future<void> _openCodeReview() async {
    // Capture the exact selected comparison before opening the modal. Do
    // not read the condensed Reading Diff or a later file selection.
    final request = _readingDiffRequest();
    if (request.commitOid == null || !_isCommitBackedDiff) return;
    final service = ref.read(codeReviewServiceProvider);
    await showDialog<void>(
      context: context,
      builder: (_) => CodeReviewDialog(service: service, request: request),
    );
  }

  Future<void> _generateReadingDiff({bool ignoreCache = false}) async {
    if (_readingDiffBusy || _readingDiffCompletion != null) {
      return;
    }
    final request = _readingDiffRequest(ignoreCache: ignoreCache);
    final generation = ++_readingDiffGeneration;
    final completion = Completer<void>();
    _activeReadingDiffRequest = request;
    _readingDiffCompletion = completion;
    _readingDiffCancelRequested = false;
    setState(() {
      _readingDiffBusy = true;
      _readingDiffProgress = const ReadingDiffGenerationProgress(
        stage: .preparing,
        completedChunks: 0,
        totalChunks: 0,
      );
      _readingDiffError = null;
      _readingDiffAgentLabel = null;
      _readingDiffModel = null;
    });
    try {
      final service = ref.read(readingDiffServiceProvider);
      final preparation = await service.prepare(request);
      if (!mounted ||
          generation != _readingDiffGeneration ||
          _readingDiffCancelRequested) {
        return;
      }
      setState(() {
        _readingDiffAgentLabel = agentDisplayName(preparation.agentType);
        _readingDiffModel = preparation.model;
      });
      if (preparation.cachedResult == null) {
        setState(() {
          _readingDiffBusy = false;
          _readingDiffProgress = null;
        });
        final confirmed = await showDialog<bool>(
          context: context,
          builder: (context) =>
              ReadingDiffConfirmationDialog(preparation: preparation),
        );
        if (!mounted ||
            confirmed != true ||
            generation != _readingDiffGeneration ||
            _readingDiffCancelRequested) {
          return;
        }
        setState(() {
          _readingDiffBusy = true;
          _readingDiffProgress = ReadingDiffGenerationProgress(
            stage: .generating,
            completedChunks: 0,
            totalChunks: preparation.chunkCount,
            currentChunk: 1,
          );
        });
      }
      final result = await service.generate(
        preparation,
        onProgress: (progress) {
          if (!mounted || generation != _readingDiffGeneration) {
            return;
          }
          setState(() => _readingDiffProgress = progress);
        },
      );
      if (!mounted ||
          generation != _readingDiffGeneration ||
          _readingDiffCancelRequested) {
        return;
      }
      setState(() {
        _readingDiffResult = result;
        _readingDiffOriginalSnapshot = preparation.rawDiff;
        _showReadingDiff = true;
        _readingDiffProgress = null;
        _readingDiffError = null;
      });
    } on AiAssistCanceledException {
      return;
    } catch (error) {
      if (mounted && generation == _readingDiffGeneration) {
        setState(() {
          _readingDiffError = error is AiAssistException
              ? error.message
              : 'Could not generate the reading diff.';
        });
      }
    } finally {
      if (identical(_activeReadingDiffRequest, request)) {
        _activeReadingDiffRequest = null;
        _readingDiffCancelRequested = false;
      }
      if (mounted && generation == _readingDiffGeneration) {
        setState(() {
          _readingDiffBusy = false;
          _readingDiffProgress = null;
        });
      }
      if (identical(_readingDiffCompletion, completion)) {
        _readingDiffCompletion = null;
      }
      if (!completion.isCompleted) {
        completion.complete();
      }
    }
  }

  void _cancelReadingDiff() {
    final activeRequest = _activeReadingDiffRequest;
    if (activeRequest != null && !_readingDiffCancelRequested) {
      _readingDiffCancelRequested = true;
      ref.read(readingDiffServiceProvider).cancel(activeRequest);
    }
  }

  Future<void> _openFile() async {
    final beside = isOpenBesideModifierPressed(Theme.of(context).platform);
    final originTabId = widget.tab.id;
    final workspace = widget.workspace;
    final file = _openableDiffFile;
    if (file == null) return;
    final relativePath = _sourceControlScope.toWorkspaceRelativePath(file.path);
    if (relativePath == null) return;
    if (widget.branchCompareCache != null) {
      // The compared revision may contain files absent from this workspace.
      // Recheck on click so a removed file cannot open as a new empty editor.
      final token = await ref
          .read(workspaceFileServiceProvider)
          .contentTokenForFile(
            workspacePath: widget.workspace.path,
            relativePath: relativePath,
          );
      if (!mounted ||
          widget.tab.id != originTabId ||
          widget.workspace.id != workspace.id)
        return;
      if (token == null) {
        _updateDiffState(() => _branchCompareExistingWorkingTreePath = null);
        ScaffoldMessenger.maybeOf(context)?.showSnackBar(
          const SnackBar(
            content: Text('File is no longer available in this workspace.'),
          ),
        );
        return;
      }
    }
    await ref
        .read(workspaceFileOpenCoordinatorProvider)
        .open<WorkspaceTabRecord>(
          workspace: workspace,
          relativePath: relativePath,
          targetOverride: beside ? CodeOpenTarget.alera : null,
          openInAlera:
              ({required workspace, required relativePath, required preview}) {
                final controller = ref.read(
                  workbenchControllerProvider.notifier,
                );
                return beside
                    ? controller.openEditorTabBeside(
                        workspace: workspace,
                        relativePath: relativePath,
                        preview: preview,
                        originTabId: originTabId,
                      )
                    : controller.openEditorTab(
                        workspace: workspace,
                        relativePath: relativePath,
                        preview: preview,
                      );
              },
        );
  }

  Future<void> _resolveBranchCompareWorkingTreePath({
    required Future<GitDiffResult> nextFuture,
    required int loadGeneration,
  }) async {
    if (widget.branchCompareCache == null) return;
    final file = _openableDiffFile;
    if (file == null) return;
    final relativePath = _sourceControlScope.toWorkspaceRelativePath(file.path);
    if (relativePath == null) return;
    final token = await ref
        .read(workspaceFileServiceProvider)
        .contentTokenForFile(
          workspacePath: widget.workspace.path,
          relativePath: relativePath,
        );
    if (!_isCurrentDiffLoad(nextFuture, loadGeneration)) return;
    _updateDiffState(() {
      _branchCompareExistingWorkingTreePath = token == null
          ? null
          : relativePath;
    });
  }

  Future<GitDiffResult> _loadFileRevisionDiff({
    required GitBackend backend,
    required WorkspaceSourceControlScope sourceControlScope,
    required String? sourceFilePath,
  }) {
    final revisionOid = widget.tab.gitDiffCommitOid;
    if (revisionOid == null || sourceFilePath == null) {
      return Future<GitDiffResult>.value(const GitDiffResult(files: []));
    }
    return backend.fileRevisionDiff(
      path: sourceControlScope.path,
      filePath: sourceFilePath,
      revisionOid: revisionOid,
      whitespaceMode: _whitespaceMode,
    );
  }

  Future<GitDiffResult> _loadCommitDiff({
    required GitBackend backend,
    required WorkspaceSourceControlScope sourceControlScope,
    required String? sourceFilePath,
    required String? sourceOldPath,
  }) {
    final commitOid = widget.tab.gitDiffCommitOid;
    if (commitOid == null) {
      return Future<GitDiffResult>.value(const GitDiffResult(files: []));
    }
    Future<GitDiffResult> load() => backend.commitDiff(
      path: sourceControlScope.path,
      commitOid: commitOid,
      parentOid: widget.tab.gitDiffParentOid,
      filePath: sourceFilePath,
      oldPath: sourceOldPath,
      whitespaceMode: _whitespaceMode,
    );
    final cache = widget.branchCompareCache;
    if (cache == null) return load();
    return cache.diff(
      key: (
        sourceControlScope.path,
        commitOid,
        widget.tab.gitDiffParentOid,
        sourceFilePath,
        sourceOldPath,
      ),
      whitespaceMode: _whitespaceMode,
      load: load,
    );
  }

  bool get _isFileRevisionDiff =>
      widget.tab.gitDiffSource == WorkspaceGitDiffSource.fileRevision;

  bool get _isCommitBackedDiff => switch (widget.tab.gitDiffSource) {
    WorkspaceGitDiffSource.commit ||
    WorkspaceGitDiffSource.pullRequest ||
    WorkspaceGitDiffSource.branchCompare => true,
    WorkspaceGitDiffSource.workingTree ||
    WorkspaceGitDiffSource.fileRevision => false,
  };

  String? get _diffSourceLabel => switch (widget.tab.gitDiffSource) {
    WorkspaceGitDiffSource.pullRequest => 'Pull Request',
    WorkspaceGitDiffSource.fileRevision =>
      '${widget.tab.gitDiffCompareRef ?? 'Revision'} @ ${_shortRevision(widget.tab.gitDiffCommitOid)}',
    WorkspaceGitDiffSource.workingTree ||
    WorkspaceGitDiffSource.commit ||
    WorkspaceGitDiffSource.branchCompare => null,
  };

  String _shortRevision(String? oid) {
    if (oid == null || oid.isEmpty) return 'unknown';
    return oid.length <= 7 ? oid : oid.substring(0, 7);
  }

  WorkspaceSourceControlScope get _sourceControlScope {
    final root = normalizeSourceControlRootRelativePath(widget.tab.gitDiffRoot);
    if (root == null) {
      return WorkspaceSourceControlScope(
        workspaceId: widget.workspace.id,
        workspacePath: widget.workspace.path,
        path: widget.workspace.path,
      );
    }
    return WorkspaceSourceControlScope(
      workspaceId: widget.workspace.id,
      workspacePath: widget.workspace.path,
      path: sourceControlRootAbsolutePath(
        workspacePath: widget.workspace.path,
        relativeRoot: root,
      ),
      relativeRoot: root,
    );
  }
}
