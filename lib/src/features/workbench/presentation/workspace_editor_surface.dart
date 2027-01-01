import 'package:alera/src/app/localization/alera_localizations.dart';

import 'dart:io';

import 'package:file_selector/file_selector.dart';

import 'dart:async';
import 'dart:math' as math;

import 'package:alera/src/app/providers.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/forms/alera_text_actions_scope.dart';
import 'package:alera/src/features/editor_assist/application/editor_assist_runner.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/management_agent/application/management_editor_context_source.dart';
import 'package:alera/src/features/workbench/presentation/editor_assist_box.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera/src/design_system/forms/alera_text_field.dart';
import 'package:alera/src/design_system/icons/alera_file_icon.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/design_system/layout/alera_dialog.dart';
import 'package:alera/src/features/keyboard/domain/key_chord.dart';
import 'package:alera/src/features/language_intelligence/application/language_intelligence_activity.dart';
import 'package:alera/src/features/language_intelligence/application/language_intelligence_manager.dart';
import 'package:alera/src/features/language_intelligence/application/language_navigation_port.dart';
import 'package:alera/src/features/language_intelligence/application/language_provider_registry.dart';
import 'package:alera/src/features/language_intelligence/application/language_server_runtime.dart';
import 'package:alera/src/features/language_intelligence/domain/language_capability.dart';
import 'package:alera/src/features/language_intelligence/domain/language_intelligence_settings.dart';
import 'package:alera/src/features/language_intelligence/domain/source_location.dart';
import 'package:alera/src/features/settings/domain/editor_syntax_theme_catalog.dart';
import 'package:alera/src/features/workbench/application/untitled_draft_store.dart';
import 'package:alera/src/features/workbench/application/workspace_scratch_drafts.dart';
import 'package:alera/src/features/workbench/application/editor_autosave_controller.dart';
import 'package:alera/src/features/workbench/application/workspace_file_preview_kind.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/application/workspace_references_controller.dart';
import 'package:alera/src/features/workbench/application/workspace_text_encoding.dart';
import 'package:alera/src/features/workbench/domain/web_preview_target.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_relative_path.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/application/workbench_repository.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_file_compare.dart';
import 'package:alera/src/features/workbench/presentation/terminal_path_drop.dart';
import 'package:alera/src/features/workbench/presentation/workspace_editor_save_perf.dart';
import 'package:alera/src/features/workbench/presentation/workspace_native_document_preview.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:code_forge/code_forge.dart' as code_forge;
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter/scheduler.dart';
import 'package:path/path.dart' as p;
import 'package:re_highlight/languages/all.dart';
import 'package:re_highlight/re_highlight.dart';

part 'workspace_editor_assist.dart';
part 'workspace_editor_language_registry.dart';
part 'workspace_editor_comments.dart';
part 'workspace_editor_language_intelligence.dart';
part 'workspace_editor_widgets.dart';
part 'workspace_editor_focus.dart';
part 'workspace_editor_reveal.dart';
part 'workspace_editor_loading.dart';
part 'workspace_editor_outline.dart';
part 'workspace_editor_save.dart';
part 'workspace_editor_text_actions.dart';
part 'workspace_editor_find.dart';
part 'workspace_editor_occurrences.dart';

enum _SharedScratchConflictChoice { useHost, keepLocal }

class const WorkspaceEditorSurface({
  super.key,
  required final Workspace workspace,
  final WorkspaceSourceControlScope? sourceControlScope,
  required final WorkspaceTabRecord tab,
  required final bool autofocus,
  final ValueChanged<String>? onOpenMermanPreview,
  required final ValueChanged<String> onOpenMarkdownViewerTab,
  final VoidCallback? onKeepPreview,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceEditorSurface> createState() =>
      _WorkspaceEditorSurfaceState();
}

class _WorkspaceEditorSurfaceState extends ConsumerState<WorkspaceEditorSurface>
    with WidgetsBindingObserver {
  late final code_forge.CodeForgeController _controller;
  late final code_forge.UndoRedoController _undoController;
  late final code_forge.FindController _findController;
  late final TextEditingController _goToLineController;
  late final FocusNode _goToLineFocusNode;
  late final ScrollController _verticalScrollController;
  late final ScrollController _horizontalScrollController;
  late WorkspaceEditorFocusNode _focusNode;
  late WorkspaceScratchDrafts _drafts;
  StreamSubscription<WorkspaceScratchDocument?>? _sharedDraftSubscription;
  bool _sharedDraftConflictShown = false;
  Timer? _draftWriteTimer;
  String get _editorWorkspacePath => widget.tab.externalFilePath == null
      ? widget.workspace.path
      : p.dirname(widget.tab.externalFilePath!);
  String? get _editorRelativePath => widget.tab.externalFilePath == null
      ? widget.tab.filePath ?? (widget.tab.isUntitled ? widget.tab.title : null)
      : p.basename(widget.tab.externalFilePath!);
  late final WorkspaceFileService _workspaceFiles;
  late final EditorSessionRegistry _editorSessions;
  late final EditorSessionHandle _sessionHandle;
  late final EditorAutosaveController _autosave;
  late final LanguageIntelligenceManager _languageIntelligence;
  late final LanguageIntelligenceActivityReporter _languageActivity;
  // The editor's dispose path may not access ref after Riverpod deactivates
  // the widget. This keepAlive registry is stable for the editor's lifetime.
  late final LanguageExtensionRegistry _languageExtensionRegistry;
  late EditorDocumentSession _document;
  Object? _loadError;
  bool _loading = true;
  bool _saving = false;
  bool _stateRefreshQueued = false;
  WorkspaceEditorPerformanceProfile? _lastPerformanceProfile;
  Offset? _lastSecondaryTapGlobalPosition;

  /// The box of each tab, so what waits there is still there on the way back
  /// and no other tab can act on it.
  final _assists = <String, _EditorAssistOpen>{};
  _EditorAssistOpen? get _assist => _assists[widget.tab.id];
  set _assist(_EditorAssistOpen? open) => open == null
      ? _assists.remove(widget.tab.id)
      : _assists[widget.tab.id] = open;

  /// A shortcut that was taken and is still held down.
  LogicalKeyboardKey? _assistHeld;
  final _assistFocus = FocusNode();
  late final OnKeyEventCallback _assistKeys = _assistShortcut;
  bool _assistLarge = false;

  /// The text that the shown difference was drawn over.
  String? _assistDrawn;

  /// Counts changes of the text while the prompt box is open.
  final _assistEdits = ValueNotifier<int>(0);

  void _rebuildForAssist(VoidCallback change) {
    if (!mounted) return;
    setState(change);
  }

  int _loadRequestId = 0;
  int _revealSequence = 0;
  late int _lastObservedDocumentVersion;
  Timer? _documentSnapshotDebounceTimer;
  Timer? _languageIntelligenceSyncTimer;
  _WorkspaceEditorSemanticSourceSnapshot? _languageSemanticSource;
  String? _languageIntelligenceWorkspaceId;
  String? _languageIntelligenceDocumentPath;
  int _languageIntelligenceSyncGeneration = 0;
  Timer? _outlineRefreshTimer;
  Timer? _selectionOccurrenceTimer;
  int _lastOccurrenceSelectionStart = -1;
  TextSelection? _lastToldSelection;
  int _lastOccurrenceSelectionEnd = -1;
  int _lastOccurrenceDocumentVersion = -1;
  bool _hasPendingDocumentSnapshot = false;
  bool _suppressControllerChangeHandling = false;
  bool _outlineOpen = false;
  bool _goToLineOpen = false;
  bool _outlineLoading = false;
  bool _outlineTruncated = false;
  int _outlineRequestId = 0;
  code_forge.CodeForgeDocumentSymbolSource? _outlineSource;
  List<code_forge.CodeForgeDocumentSymbol> _outlineSymbols = const [];

  void _setGoToLineOpen(bool value) {
    if (_goToLineOpen == value) return;
    setState(() => _goToLineOpen = value);
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _controller = code_forge.CodeForgeController();
    _languageExtensionRegistry = ref.read(languageExtensionRegistryProvider);
    _controller.nativeSyntaxStatus.addListener(_handleNativeSyntaxStatus);
    _lastObservedDocumentVersion = _controller.documentVersion;
    _applyEditorSettings(
      normalizeWorkspaceEditorTabSize(
        ref.read(settingsControllerProvider).editor.tabSize,
      ),
    );
    _undoController = code_forge.UndoRedoController();
    _findController = code_forge.FindController(_controller);
    _goToLineController = TextEditingController();
    _goToLineFocusNode = FocusNode(debugLabel: 'WorkspaceEditorGoToLine');
    _verticalScrollController = ScrollController();
    _horizontalScrollController = ScrollController();
    _focusNode = WorkspaceEditorFocusNode();
    _drafts = _createDrafts(widget.workspace.id);
    _workspaceFiles = ref.read(workspaceFileServiceProvider);
    _editorSessions = ref.read(editorSessionRegistryProvider);
    _languageIntelligence = ref.read(languageIntelligenceManagerProvider);
    _languageActivity = ref.read(languageIntelligenceActivityProvider);
    _sessionHandle = EditorSessionHandle(
      isDirty: _isDirty,
      save: _save,
      discard: _discardChanges,
      snapshotText: () => _controller.text,
      view: _selectionView,
      showProposal: _showProposal,
      isReadyForMcpRead: () => mounted && !_loading && _loadError == null,
      reveal: _revealOrDefer,
      reload: _reloadFromDiskAfterExternalChange,
      runNavigationCommand: (command) => switch (command) {
        EditorSessionNavigationCommand.goToDefinition => _goToDefinition(),
        EditorSessionNavigationCommand.goToImplementation =>
          _goToImplementation(),
        EditorSessionNavigationCommand.findReferences => _findReferences(),
        EditorSessionNavigationCommand.editorAssist => Future<void>.sync(
          () => _openEditorAssist(fromKey: true),
        ),
      },
    );
    _controller.addListener(_handleControllerChanged);
    FocusManager.instance.addEarlyKeyEventHandler(_assistKeys);
    _document = _editorSessions.documentFor(widget.tab.id);
    final editorSettings = ref.read(settingsControllerProvider).editor;
    _autosave = EditorAutosaveController(
      enabled: editorSettings.autosaveEnabled,
      debounce: editorSettings.autosaveDebounce,
      isDirty: _isDirty,
      isReady: _isReadyForAutosave,
      save: _saveAutomatically,
      onError: _handleAutosaveError,
    );
    ref.listenManual(
      settingsControllerProvider.select((settings) => settings.editor),
      (previous, next) {
        _autosave.updateSettings(
          enabled: next.autosaveEnabled,
          debounce: next.autosaveDebounce,
        );
        if (previous?.languageIntelligence != next.languageIntelligence) {
          unawaited(
            _refreshLanguageIntelligenceDocument(
              settings: next.languageIntelligence,
            ),
          );
        }
      },
    );
    _registerSession(widget.tab.id);
    _restoreDocumentOrLoad();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.inactive ||
        state == AppLifecycleState.hidden ||
        state == AppLifecycleState.paused ||
        state == AppLifecycleState.detached) {
      if (widget.tab.isUntitled) _flushDraftWrite(widget.tab.id);
    }
  }

  @override
  void didUpdateWidget(covariant WorkspaceEditorSurface oldWidget) {
    super.didUpdateWidget(oldWidget);
    final workspaceChanged = oldWidget.workspace.id != widget.workspace.id;
    if (oldWidget.tab.id != widget.tab.id || workspaceChanged) {
      unawaited(_sharedDraftSubscription?.cancel());
      _sharedDraftSubscription = null;
      _sharedDraftConflictShown = false;
    }
    if (workspaceChanged && oldWidget.tab.isUntitled) {
      _flushDraftWrite(oldWidget.tab.id);
    }
    if (workspaceChanged) {
      _drafts = _createDrafts(widget.workspace.id);
    }
    if (oldWidget.tab.id != widget.tab.id ||
        oldWidget.workspace.path != widget.workspace.path ||
        oldWidget.tab.filePath != widget.tab.filePath ||
        oldWidget.tab.externalFilePath != widget.tab.externalFilePath) {
      // `_document` still belongs to the tab being left.
      if (!workspaceChanged && oldWidget.tab.isUntitled) {
        _flushDraftWrite(oldWidget.tab.id);
      }
      _rememberEditorViewState();
      // The marks are of the tab being left, and are drawn again on return.
      if (_assistDrawn != null) {
        _assistDrawn = null;
        _controller.clearGitDiffDecorations();
      }
      _removeNativeSyntaxActivityForPath(oldWidget.tab.filePath);
      unawaited(_closeLanguageIntelligenceDocument());
      _resetLanguageIntelligenceSource();
      _autosave.cancelPending();
      _flushPendingDocumentSnapshot(refreshState: false, notifyAutosave: false);
      _materializeNativeDirtySnapshot();
      _replaceFocusNode();
      _editorSessions.unregister(oldWidget.tab.id, _sessionHandle);
      _document = _editorSessions.documentFor(widget.tab.id);
      if (oldWidget.tab.id == widget.tab.id &&
          (oldWidget.tab.filePath != widget.tab.filePath ||
              oldWidget.tab.externalFilePath != widget.tab.externalFilePath)) {
        _document.clearSnapshot();
      }
      _resetOutlineForDocumentChange();
      _clearSelectedOccurrences();
      _registerSession(widget.tab.id);
      _restoreDocumentOrLoad();
    }
  }

  WorkspaceScratchDrafts _createDrafts(String workspaceId) {
    final repository = ref.read(workbenchRepositoryProvider);
    final shared = switch (repository) {
      WorkbenchSharedScratchRepository sharedRepository => sharedRepository,
      _ => null,
    };
    return WorkspaceScratchDrafts(
      workspaceId: workspaceId,
      local: UntitledDraftStore.shared,
      shared: shared,
    );
  }

  @override
  void deactivate() {
    // The framework unmounts children before calling dispose(), so by then the
    // editor's Scrollable has detached from the scroll controllers and every
    // offset reads as absent. deactivate() still runs with them attached.
    _rememberEditorViewState();
    super.deactivate();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    unawaited(_sharedDraftSubscription?.cancel());
    if (widget.tab.isUntitled) _flushDraftWrite(widget.tab.id);
    _draftWriteTimer?.cancel();
    _selectionOccurrenceTimer?.cancel();
    _languageIntelligenceSyncTimer?.cancel();
    unawaited(_closeLanguageIntelligenceDocument());
    _outlineRefreshTimer?.cancel();
    _flushPendingDocumentSnapshot(refreshState: false, notifyAutosave: false);
    _materializeNativeDirtySnapshot();
    _autosave.dispose();
    _editorSessions.unregister(widget.tab.id, _sessionHandle);
    _focusNode.suppressThirdPartyListeners();
    _focusNode.unfocus();
    _controller.removeListener(_handleControllerChanged);
    _removeNativeSyntaxActivityForPath(widget.tab.filePath);
    _controller.nativeSyntaxStatus.removeListener(_handleNativeSyntaxStatus);
    _findController.dispose();
    _goToLineController.dispose();
    _goToLineFocusNode.dispose();
    _undoController.dispose();
    _controller.dispose();
    _verticalScrollController.dispose();
    FocusManager.instance.removeEarlyKeyEventHandler(_assistKeys);
    _assistEdits.dispose();
    _assistFocus.dispose();
    _horizontalScrollController.dispose();
    _focusNode.dispose();
    super.dispose();
  }

  void _watchSharedDraft(String tabId) {
    unawaited(_sharedDraftSubscription?.cancel());
    _sharedDraftSubscription = _drafts.watch(tabId).listen((remote) {
      if (!mounted || widget.tab.id != tabId || remote == null) return;
      if (_drafts.isConfirmedLocalWrite(remote)) {
        _drafts.acceptRemote(remote);
        _document.setSharedScratchSyncedContent(remote.content);
        return;
      }
      if (remote.content == _controller.text) {
        _drafts.acceptRemote(remote);
        _document.setSharedScratchSyncedContent(remote.content);
        return;
      }
      if (_document.matchesSharedScratchSyncedContent(_controller.text)) {
        _drafts.acceptRemote(remote);
        _document.acceptUntitled(remote.content);
        _document.setSharedScratchSyncedContent(remote.content);
        _replaceControllerText(remote.content);
        _scheduleOutlineRefresh(immediate: true);
        return;
      }
      _document.setSharedScratchSyncedContent(remote.content);
      unawaited(
        _drafts
            .preserveConflict(tabId, _controller.text, remote)
            .then((_) => _showSharedScratchConflict(tabId))
            .catchError((Object error) {
              if (mounted) {
                _showToast(
                  context.trTemplate(
                    'Scratch conflict recovery failed: {error}',
                    {'error': '$error'},
                  ),
                  tone: .error,
                );
              }
            }),
      );
    });
  }

  Future<void> _showSharedScratchConflict(String tabId) async {
    if (!mounted || _sharedDraftConflictShown) return;
    final conflict = _drafts.conflictFor(tabId);
    if (conflict == null) return;
    _sharedDraftConflictShown = true;
    try {
      final choice = await showDialog<_SharedScratchConflictChoice>(
        context: context,
        barrierDismissible: false,
        builder: (context) => AlertDialog(
          title: Text(context.tr('Scratch Versions Differ')),
          content: Text(
            context.tr(
              'Both the local and Host versions are saved. Choose which version to use in this tab.',
            ),
          ),
          actions: <Widget>[
            TextButton(
              onPressed: () =>
                  Navigator.of(context)
                      .pop(_SharedScratchConflictChoice.useHost),
              child: Text(context.tr('Use Host Version')),
            ),
            FilledButton(
              onPressed: () =>
                  Navigator.of(context)
                      .pop(_SharedScratchConflictChoice.keepLocal),
              child: Text(context.tr('Keep Local Version')),
            ),
          ],
        ),
      );
      if (!mounted || widget.tab.id != tabId || choice == null) return;
      if (choice == _SharedScratchConflictChoice.useHost) {
        final host = await _drafts.resolveConflictUseHost(tabId);
        if (!mounted || widget.tab.id != tabId) return;
        _document.acceptUntitled(host.content);
        _document.setSharedScratchSyncedContent(host.content);
        _replaceControllerText(host.content);
        _undoController.clear();
        _scheduleOutlineRefresh(immediate: true);
      } else {
        final saved = await _drafts.resolveConflictKeepLocal(tabId);
        if (!mounted || widget.tab.id != tabId) return;
        _document.setSharedScratchSyncedContent(saved.content);
        _showToast('Local scratch version synchronized', tone: .success);
      }
      _refreshStateSafely();
    } catch (error) {
      if (mounted && widget.tab.id == tabId) {
        _showToast(
          context.trTemplate(
            'Scratch conflict could not be resolved: {error}',
            {'error': '$error'},
          ),
          tone: .error,
        );
      }
    } finally {
      _sharedDraftConflictShown = false;
    }
  }

  Future<void> _writeScratchDraft(String tabId, String content) async {
    try {
      await _drafts.write(tabId, content);
    } catch (_) {
      if (mounted &&
          widget.tab.id == tabId &&
          _drafts.conflictFor(tabId) != null) {
        unawaited(_showSharedScratchConflict(tabId));
      }
      rethrow;
    }
    if (mounted && widget.tab.id == tabId) {
      _document.setSharedScratchSyncedContent(
        _drafts.confirmedDocument(tabId)?.content,
      );
    }
  }

  void _handleNativeSyntaxStatus() {
    final status = _controller.nativeSyntaxStatus.value;
    final filePath = widget.tab.filePath;
    if (filePath == null) return;
    final language = _languageExtensionRegistry.languageForPath(filePath)?.id;
    if (language == null) return;
    if (status.state == code_forge.CodeForgeNativeSyntaxState.disabled) {
      _languageActivity.removeStructuralParserDocument(
        language: language,
        documentId: filePath,
      );
      return;
    }
    _languageActivity.reportStructuralParserDocument(
      StructuralParserDocumentSnapshot(
        language: language,
        documentId: filePath,
        state: switch (status.state) {
          code_forge.CodeForgeNativeSyntaxState.parsing =>
            StructuralParserActivityState.parsing,
          code_forge.CodeForgeNativeSyntaxState.ready =>
            StructuralParserActivityState.ready,
          code_forge.CodeForgeNativeSyntaxState.unsupported =>
            StructuralParserActivityState.unsupported,
          code_forge.CodeForgeNativeSyntaxState.failed =>
            StructuralParserActivityState.failed,
          code_forge.CodeForgeNativeSyntaxState.disabled =>
            StructuralParserActivityState.unsupported,
        },
        revision: status.revision,
        currentByteOffset: status.currentByteOffset,
        totalBytes: status.totalBytes,
        detail: status.error,
      ),
    );
  }

  void _removeNativeSyntaxActivityForPath(String? filePath) {
    if (filePath == null) return;
    final language = _languageExtensionRegistry.languageForPath(filePath)?.id;
    if (language != null) {
      _languageActivity.removeStructuralParserDocument(
        language: language,
        documentId: filePath,
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final filePath = _editorRelativePath;
    if (filePath == null) {
      return const _EditorMessage(message: 'This editor tab has no file.');
    }
    final editorSettings = ref.watch(
      settingsControllerProvider.select((settings) => settings.editor),
    );
    final effectiveTabSize = normalizeWorkspaceEditorTabSize(
      editorSettings.tabSize,
    );
    _applyEditorSettings(effectiveTabSize);
    final editorTheme = editorSyntaxThemeForName(editorSettings.themeName);
    final rootStyle = editorSyntaxRootStyleForName(editorSettings.themeName);
    final effectiveThemeName =
        editorSyntaxThemeEntryForName(editorSettings.themeName)?.name ??
        EditorSyntaxThemeNames.alera;
    final languageRegistry = ref.watch(languageExtensionRegistryProvider);
    final syntaxLanguageId = workspaceEditorSyntaxLanguageIdForPath(
      filePath: filePath,
      registry: languageRegistry,
    );
    final enableNativeSyntax = workspaceEditorNativeSyntaxEnabled(
      filePath: filePath,
      registry: languageRegistry,
      settings: editorSettings.languageIntelligence,
    );
    final performanceProfile = workspaceEditorPerformanceProfile(
      lineCount: _controller.lineCount,
      contentLength: _document.currentText?.length ?? 0,
    );
    _lastPerformanceProfile = performanceProfile;
    Widget content;
    if (_loading) {
      content = const Center(child: CircularProgressIndicator());
    } else if (_loadError case final loadError?) {
      content = workspaceEditorIsUnsupportedFileError(loadError)
          ? WorkspaceNativeDocumentPreview(
              key: ValueKey((_editorWorkspacePath, filePath)),
              root: _editorWorkspacePath,
              relativePath: filePath,
              onOpenWithDefaultApplication: () =>
                  unawaited(_openWithDefaultApplication(filePath)),
              fallback: WorkspaceEditorUnsupportedFileView(
                onOpenWithDefaultApplication: () =>
                    unawaited(_openWithDefaultApplication(filePath)),
              ),
            )
          : _EditorMessage(message: _messageFor(loadError));
    } else {
      content = Stack(
        children: <Widget>[
          Listener(
            onPointerDown: _captureEditorPointerDown,
            child: CallbackShortcuts(
              bindings: <ShortcutActivator, VoidCallback>{
                const SingleActivator(
                  LogicalKeyboardKey.slash,
                  control: true,
                ): () => _toggleEditorComment(
                  filePath: filePath,
                  languageId: syntaxLanguageId,
                ),
                const SingleActivator(
                  LogicalKeyboardKey.slash,
                  meta: true,
                ): () => _toggleEditorComment(
                  filePath: filePath,
                  languageId: syntaxLanguageId,
                ),
                const SingleActivator(LogicalKeyboardKey.keyG, control: true):
                    _openGoToLine,
                const SingleActivator(LogicalKeyboardKey.keyG, meta: true):
                    _openGoToLine,
              },
              child: Focus(
                canRequestFocus: false,
                onKeyEvent: _handleEditorKeyboardKey,
                child: code_forge.CodeForge(
                  key: ValueKey<String>(
                    workspaceEditorCodeForgeKey(
                      tabId: widget.tab.id,
                      filePath: filePath,
                      themeName: effectiveThemeName,
                    ),
                  ),
                  controller: _controller,
                  undoController: _undoController,
                  findController: _findController,
                  verticalScrollController: _verticalScrollController,
                  horizontalScrollController: _horizontalScrollController,
                  focusNode: _focusNode,
                  autoFocus: widget.autofocus,
                  contextMenuLabel: context.tr,
                  lineWrap: performanceProfile.lineWrap,
                  enableLocalSuggestions: false,
                  enableGuideLines: performanceProfile.guideLines,
                  enableFolding: performanceProfile.folding,
                  largeFilePerformanceMode:
                      performanceProfile.largeFilePerformanceMode,
                  enableGutter: true,
                  enableGutterDivider: false,
                  editorTheme: editorTheme,
                  language: performanceProfile.syntaxHighlighting
                      ? workspaceEditorSyntaxModeForPath(
                          filePath: filePath,
                          registry: languageRegistry,
                          syntaxLanguageId: syntaxLanguageId,
                        )
                      : _plainTextLanguage,
                  languageId: syntaxLanguageId,
                  enableNativeSyntax: enableNativeSyntax,
                  tabSize: effectiveTabSize,
                  useSpaceAsTab: true,
                  keyboardShotcuts: workspaceEditorKeyboardShortcutsForPlatform(
                    Theme.of(context).platform,
                  ),
                  finderBuilder: (context, findController) =>
                      _WorkspaceEditorFindBar(
                        controller: findController,
                        onClose: _closeEditorFind,
                      ),
                  scrollbarDecoration: workspaceEditorScrollbarDecoration(),
                  innerPadding: workspaceEditorContentPadding,
                  suggestionStyle: _editorOverlayStyle(context),
                  customContextMenuItems: _editorContextMenuItems(context),
                  onNavigationClick: (_) =>
                      unawaited(_goToImplementationOrDefinition()),
                  textStyle: Theme.of(context).textTheme.bodyMedium?.copyWith(
                    fontFamily: 'JetBrains Mono',
                    color: rootStyle.color ?? AleraTokens.foreground,
                    height: 1.35,
                  ),
                ),
              ),
            ),
          ),
          ?_editorAssistOverlay(
            context,
            large: performanceProfile.largeFilePerformanceMode,
          ),
          if (_saving)
            const Positioned(
              top: AleraTokens.space8,
              right: AleraTokens.space8,
              child: SizedBox.square(
                dimension: AleraTokens.space16,
                child: CircularProgressIndicator(strokeWidth: 2),
              ),
            ),
        ],
      );
    }
    return CallbackShortcuts(
      bindings: <ShortcutActivator, VoidCallback>{
        workspaceEditorKeyboardShortcutsForPlatform(Theme.of(context).platform)
                .showFindBar:
            _openEditorFind,
      },
      child: DecoratedBox(
        decoration: const BoxDecoration(color: AleraTokens.bg),
        child: Column(
          crossAxisAlignment: .stretch,
          children: <Widget>[
            _EditorFileBar(
              path: widget.tab.isUntitled
                  ? widget.tab.title
                  : widget.tab.externalFilePath ??
                        workspaceEditorDisplayPath(
                          workspace: widget.workspace,
                          filePath: filePath,
                        ),
              dirty: _document.isDirty,
              saving: _saving,
              encodingSelection: WorkspaceTextEncodingSelection.fromEncoding(
                _document.requestedEncoding,
              ),
              detectedEncoding: _document.encoding,
              onEncodingSelected: widget.tab.isUntitled || _loading || _saving
                  ? null
                  : (selection) => unawaited(_changeEncoding(selection)),
              onViewDiff: widget.tab.filePath != null && !_loading
                  ? () => unawaited(_openDiffForFile())
                  : null,
              onSave:
                  (_document.isDirty || widget.tab.isUntitled) &&
                      !_loading &&
                      !_saving
                  ? () => unawaited(_save())
                  : null,
              onDiscard: _document.isDirty && !_loading && !_saving
                  ? () => unawaited(_discardChanges())
                  : null,
              onOpenPreview: widget.tab.filePath == null
                  ? null
                  : _openPreviewActionFor(filePath),
              outlineOpen: _outlineOpen,
              onToggleOutline: _loading || _loadError != null
                  ? null
                  : _toggleOutline,
            ),
            if (_goToLineOpen)
              _WorkspaceEditorGoToLineBar(
                controller: _goToLineController,
                focusNode: _goToLineFocusNode,
                lineCount: _controller.lineCount,
                onSubmit: _goToLine,
                onClose: _closeGoToLine,
              ),
            const Divider(height: 1, color: AleraTokens.borderSubtle),
            Expanded(
              child: Row(
                crossAxisAlignment: .stretch,
                children: <Widget>[
                  Expanded(child: content),
                  if (_outlineOpen) ...<Widget>[
                    const VerticalDivider(
                      width: 1,
                      thickness: 1,
                      color: AleraTokens.borderSubtle,
                    ),
                    SizedBox(
                      width: 280,
                      child: _EditorOutlinePanel(
                        loading: _outlineLoading,
                        symbols: _outlineSymbols,
                        truncated: _outlineTruncated,
                        source: _outlineSource,
                        onRefresh: _loading ? null : _refreshOutline,
                        onSelect: _navigateToOutlineSymbol,
                      ),
                    ),
                  ],
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }

  VoidCallback? _openPreviewActionFor(String filePath) {
    if (isWorkspaceMermanFilePath(filePath) &&
        widget.onOpenMermanPreview != null) {
      return () => widget.onOpenMermanPreview?.call(filePath);
    }
    if (isWorkspaceMarkdownFilePath(filePath)) {
      return () => widget.onOpenMarkdownViewerTab(filePath);
    }
    if (WebPreviewTarget.file(filePath) case final target?) {
      return () => unawaited(_openWebPreview(target));
    }
    return null;
  }

  Future<void> _openWebPreview(WebPreviewTarget target) async {
    try {
      await ref
          .read(workbenchControllerProvider.notifier)
          .openWebPreviewTab(workspace: widget.workspace, target: target);
    } catch (_) {
      if (mounted) _showToast('Could not open the preview.', tone: .error);
    }
  }

  Future<void> _openWithDefaultApplication(String filePath) async {
    try {
      final result = await ref
          .read(workspaceFolderOpenerProvider)
          .openWithDefaultApplication(
            terminalAbsolutePath(
              rootPath: _editorWorkspacePath,
              relativePath: filePath,
            ),
          );
      if (!mounted || _editorRelativePath != filePath || result.ok) return;
      _showToast(
        result.message ?? 'Could not open item with the default application.',
        tone: .error,
      );
    } catch (_) {
      if (!mounted || _editorRelativePath != filePath) return;
      _showToast(
        'Could not open item with the default application.',
        tone: .error,
      );
    }
  }

  Future<void> _openDiffForFile() async {
    final beside = isOpenBesideModifierPressed(Theme.of(context).platform);
    final originTabId = widget.tab.id;
    final workspace = widget.workspace;
    final filePath = widget.tab.filePath;
    bool currentSource() =>
        mounted &&
        widget.tab.id == originTabId &&
        widget.workspace.id == workspace.id &&
        widget.tab.filePath == filePath;
    if (filePath == null) {
      return;
    }
    final diffTarget = workspaceEditorDiffTargetForFile(
      workspace: workspace,
      filePath: filePath,
      sourceControlScope: widget.sourceControlScope,
    );
    if (diffTarget == null) {
      _showToast('No Git diff for this file');
      return;
    }
    try {
      final status = await ref
          .read(gitBackendProvider)
          .statusForPath(
            path: diffTarget.gitPath,
            filePath: diffTarget.gitFilePath,
          );
      final entries = status.entriesForPath(diffTarget.gitFilePath);
      if (!currentSource()) {
        return;
      }
      if (entries.isEmpty) {
        _showToast('No Git diff for this file');
        return;
      }
      if (entries.length == 1) {
        await ref
            .read(workbenchControllerProvider.notifier)
            .openGitDiffTab(
              workspace: workspace,
              relativePath: filePath,
              area: entries.single.area,
              scope: .file,
              gitDiffRoot: diffTarget.gitDiffRoot,
              preview: true,
              beside: beside,
              originTabId: originTabId,
            );
        return;
      }
      final choice = await _showDiffChoiceMenu(entries);
      if (!currentSource() || choice == null) {
        return;
      }
      if (choice.allForFile) {
        await ref
            .read(workbenchControllerProvider.notifier)
            .openGitDiffTab(
              workspace: workspace,
              relativePath: filePath,
              scope: .fileAll,
              gitDiffRoot: diffTarget.gitDiffRoot,
              preview: true,
              beside: beside,
              originTabId: originTabId,
            );
        return;
      }
      await ref
          .read(workbenchControllerProvider.notifier)
          .openGitDiffTab(
            workspace: workspace,
            relativePath: filePath,
            area: choice.area,
            scope: .file,
            gitDiffRoot: diffTarget.gitDiffRoot,
            preview: true,
            beside: beside,
            originTabId: originTabId,
          );
    } catch (_) {
      if (mounted) {
        _showToast('Could not open Git diff', tone: .error);
      }
    }
  }

  Future<_DiffOpenChoice?> _showDiffChoiceMenu(List<GitChangeEntry> entries) {
    final overlay =
        Navigator.of(context).overlay!.context.findRenderObject()! as RenderBox;
    return showMenu<_DiffOpenChoice>(
      context: context,
      position: .fromLTRB(
        overlay.size.width - 280,
        AleraTokens.sidebarHeaderHeight,
        AleraTokens.space16,
        0,
      ),
      items: <PopupMenuEntry<_DiffOpenChoice>>[
        for (final entry in entries)
          PopupMenuItem<_DiffOpenChoice>(
            value: _DiffOpenChoice(area: entry.area),
            child: Text(context.tr('${entry.area.label} changes')),
          ),
        const PopupMenuDivider(height: AleraTokens.space8),
        PopupMenuItem<_DiffOpenChoice>(
          value: const _DiffOpenChoice(allForFile: true),
          child: Text(context.tr('All changes for file')),
        ),
      ],
    );
  }

  bool _isDirty() => _hasPendingDocumentSnapshot || _document.isDirty;

  void _materializeNativeDirtySnapshot() {
    if (!_document.nativeBacked ||
        !_document.isDirty ||
        _document.currentText != null) {
      return;
    }
    _document.updateCurrentText(_controller.text);
  }

  Future<code_forge.WorkspaceSourceInfo> _openControllerFromWorkspace({
    required String workspacePath,
    required String relativePath,
    required int tabSize,
    native.WorkspaceTextEncoding? encoding,
  }) async {
    _suppressControllerChangeHandling = true;
    try {
      final info = await _controller.openWorkspaceFile(
        workspacePath: workspacePath,
        relativePath: relativePath,
        tabSize: tabSize,
        encoding: _toCodeForgeEncoding(encoding),
      );
      _lastObservedDocumentVersion = _controller.documentVersion;
      return info;
    } finally {
      _suppressControllerChangeHandling = false;
    }
  }

  void _replaceControllerText(String text) {
    _suppressControllerChangeHandling = true;
    try {
      _controller.text = text;
      _lastObservedDocumentVersion = _controller.documentVersion;
    } finally {
      _suppressControllerChangeHandling = false;
    }
  }

  void _refreshStateSafely() {
    if (!mounted) {
      return;
    }
    final phase = SchedulerBinding.instance.schedulerPhase;
    if (phase == SchedulerPhase.idle ||
        phase == SchedulerPhase.postFrameCallbacks) {
      setState(() {});
      return;
    }
    if (_stateRefreshQueued) {
      return;
    }
    _stateRefreshQueued = true;
    SchedulerBinding.instance.addPostFrameCallback((_) {
      _stateRefreshQueued = false;
      if (mounted) {
        setState(() {});
      }
    });
  }

  void _setEditorState(VoidCallback update) {
    setState(update);
  }

  void _registerSession(String tabId) {
    _editorSessions.register(tabId, _sessionHandle);
  }

  void _replaceFocusNode() {
    final previous = _focusNode;
    previous.suppressThirdPartyListeners();
    previous.unfocus();
    _focusNode = WorkspaceEditorFocusNode();
    SchedulerBinding.instance.addPostFrameCallback((_) {
      previous.dispose();
    });
  }

  void _applyEditorSettings(int tabSize) {
    if (_controller.tabSize != tabSize) {
      _controller.tabSize = tabSize;
    }
    if (!_controller.useSpaceAsTab) {
      _controller.useSpaceAsTab = true;
    }
  }

  int _currentEditorTabSize() {
    return normalizeWorkspaceEditorTabSize(
      ref.read(settingsControllerProvider).editor.tabSize,
    );
  }

  void _scheduleDraftWrite() {
    if (!widget.tab.isUntitled || _loading) return;
    _draftWriteTimer?.cancel();
    final tabId = widget.tab.id;
    _draftWriteTimer = Timer(const Duration(seconds: 2), () {
      unawaited(
        _writeScratchDraft(
          tabId,
          _controller.text,
        ).catchError(_showDraftWriteError),
      );
    });
  }

  void _flushDraftWrite(String tabId) {
    if (_loading || _loadError != null) return;
    _draftWriteTimer?.cancel();
    _draftWriteTimer = null;
    unawaited(
      _writeScratchDraft(
        tabId,
        _controller.text,
      ).catchError(_showDraftWriteError),
    );
  }

  void _showDraftWriteError(Object error) {
    if (!mounted) return;
    _showToast(
      context.trTemplate('Draft autosave failed: {error}', {'error': '$error'}),
      tone: .error,
    );
  }

  void _showToast(String message, {AleraToastTone tone = AleraToastTone.info}) {
    if (!mounted) {
      return;
    }
    AleraToast.show(context, message: context.tr(message), tone: tone);
  }

  String _messageFor(Object error) {
    if (error is native.WorkspaceFileError) {
      return switch (error.kind) {
        native.WorkspaceFileErrorKind.unsupported => 'File cannot be edited',
        native.WorkspaceFileErrorKind.notFound => 'File not found',
        native.WorkspaceFileErrorKind.outsideWorkspace =>
          'File is outside the workspace',
        native.WorkspaceFileErrorKind.protectedPath => 'File is protected',
        native.WorkspaceFileErrorKind.conflict => 'File changed on disk',
        _ => 'File operation failed',
      };
    }
    return 'File operation failed';
  }
}

@visibleForTesting
const int workspaceEditorLargeFileLineThreshold = 5000;

@visibleForTesting
const int workspaceEditorLargeFileCharacterThreshold = 512 * 1024;
const Duration workspaceEditorLargeFileSnapshotDebounce = Duration(
  milliseconds: 75,
);

typedef WorkspaceEditorPerformanceProfile = ({
  bool lineWrap,
  bool guideLines,
  bool folding,
  bool syntaxHighlighting,
  bool largeFilePerformanceMode,
});

@visibleForTesting
WorkspaceEditorPerformanceProfile workspaceEditorPerformanceProfile({
  required int lineCount,
  required int contentLength,
}) {
  final largeFile =
      lineCount >= workspaceEditorLargeFileLineThreshold ||
      contentLength >= workspaceEditorLargeFileCharacterThreshold;
  return (
    lineWrap: !largeFile,
    guideLines: !largeFile,
    folding: !largeFile,
    syntaxHighlighting: !largeFile,
    largeFilePerformanceMode: largeFile,
  );
}

@visibleForTesting
bool workspaceEditorShouldDeferDocumentSnapshot({
  required int lineCount,
  required int contentLength,
}) {
  return lineCount >= workspaceEditorLargeFileLineThreshold ||
      contentLength >= workspaceEditorLargeFileCharacterThreshold;
}

@visibleForTesting
bool workspaceEditorShouldSyncControllerText({
  required int previousDocumentVersion,
  required int currentDocumentVersion,
}) {
  return previousDocumentVersion != currentDocumentVersion;
}

@visibleForTesting
bool workspaceEditorShouldRefreshSurface({
  required bool wasDirty,
  required bool isDirty,
  required WorkspaceEditorPerformanceProfile previousProfile,
  required WorkspaceEditorPerformanceProfile currentProfile,
}) {
  return wasDirty != isDirty || previousProfile != currentProfile;
}

@visibleForTesting
code_forge.ScrollbarDecoration workspaceEditorScrollbarDecoration() {
  return const code_forge.ScrollbarDecoration(
    showLineNumberIndicator: false,
    thickness: 6,
    thumbColor: AleraTokens.foregroundMuted,
    interactive: true,
    minThumbLength: 24,
    crossAxisMargin: 2,
    mainAxisMargin: 2,
    trackVisibility: false,
    trackColor: Colors.transparent,
    trackBorderColor: Colors.transparent,
  );
}

/// Preserve scrollable space below the final line, clear of the 30px shell
/// status bar. CodeForge includes innerPadding in the actual scroll extent.
/// Shared by the editor and Git Diff panes in production.
const double workspaceEditorBottomScrollPadding =
    AleraTokens.statusBarHeight + AleraTokens.space8;

@visibleForTesting
const EdgeInsets workspaceEditorContentPadding = EdgeInsets.only(
  bottom: workspaceEditorBottomScrollPadding,
);

/// Keep the existing top/left/right text inset in editable Git diffs.
/// Shared by production diff panes and editor tests.
const EdgeInsets workspaceDiffEditorContentPadding = EdgeInsets.fromLTRB(
  AleraTokens.space8,
  AleraTokens.space8,
  AleraTokens.space8,
  workspaceEditorBottomScrollPadding,
);

class const _DiffOpenChoice({
  final GitChangeArea? area,
  final bool allForFile = false,
});

typedef WorkspaceEditorDiffTarget = ({
  String gitPath,
  String gitFilePath,
  String? gitDiffRoot,
});

@visibleForTesting
WorkspaceEditorDiffTarget? workspaceEditorDiffTargetForFile({
  required Workspace workspace,
  required String filePath,
  required WorkspaceSourceControlScope? sourceControlScope,
}) {
  final sourceFilePath = sourceControlScope?.toSourceRelativePath(filePath);
  if (sourceControlScope != null && sourceFilePath == null) {
    return null;
  }
  return (
    gitPath: sourceControlScope?.path ?? workspace.path,
    gitFilePath: sourceFilePath ?? filePath,
    gitDiffRoot: sourceControlScope?.relativeRoot,
  );
}

String workspaceEditorDisplayPath({
  required Workspace workspace,
  required String filePath,
}) {
  if (!p.isAbsolute(filePath)) {
    return filePath;
  }
  return workspaceRelativePath(
        workspacePath: workspace.path,
        filePath: filePath,
      ) ??
      filePath;
}
