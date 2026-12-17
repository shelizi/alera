import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';
import 'dart:convert';

import 'package:crypto/crypto.dart' as crypto;

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_browse_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_editor_actions.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_layout_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_read_cache.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_editor_tab_size_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_editor_theme_controller.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_theme.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_editor_autosave_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_editor_autosave_scheduler.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_tab_size.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_smart_edit.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_outline.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_editor_find_bar.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_code_field.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_go_to_line_dialog.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_outline_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_language_navigation_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_syntax_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// An unsaved in-memory draft keeps the exact baseline for optimistic saves.
typedef MobileWorkspaceEditorDraft = ({
  String originalText,
  String originalSha256,
  TextEditingValue value,
  bool autosaveBlocked,
});

/// Edits only a fully downloaded UTF-8 file, and saves with the original
/// SHA-256 precondition so a simultaneous desktop/agent change isn't lost.
class WorkspaceTextEditorScreen extends ConsumerStatefulWidget {
  const WorkspaceTextEditorScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.relativePath,
    required this.originalText,
    required this.originalSha256,
    this.initialSelection,
    this.embedded = false,
    this.initialDraft,
    this.initialAutosaveBlocked = false,
    this.onDraftChanged,
    this.onSavingChanged,
    this.onSaved,
    this.navigationTargetBlocked,
    this.expectedClient,
    this.diffReference,
    this.diffReferenceLine,
    this.restoreDraftDescription,
    this.validateRestoreSnapshot,
  });

  final String hostId;
  final String workspaceId;
  final String relativePath;
  final String originalText;
  final String originalSha256;
  final TextSelection? initialSelection;
  final bool embedded;
  final TextEditingValue? initialDraft;
  final bool initialAutosaveBlocked;
  final ValueChanged<MobileWorkspaceEditorDraft?>? onDraftChanged;
  final ValueChanged<bool>? onSavingChanged;
  final VoidCallback? onSaved;

  /// Embedded workspaces supply their retained draft registry. Nested editor
  /// routes also block opening a second editable copy of an ancestor.
  final bool Function(String path)? navigationTargetBlocked;

  /// Diff editors are pinned to the authenticated connection that supplied
  /// their verified baseline. Reconnection must not authorize a save.
  final MobileRuntimeClient? expectedClient;
  final MobileWorkspaceFileDiff? diffReference;
  final int? diffReferenceLine;
  final String? restoreDraftDescription;
  final Future<void> Function()? validateRestoreSnapshot;

  @override
  ConsumerState<WorkspaceTextEditorScreen> createState() =>
      _WorkspaceTextEditorScreenState();
}

enum _EditorCommand {
  undo,
  redo,
  indent,
  outdent,
  goToLine,
  newLine,
  comment,
  outline,
}

class _LanguageRun {
  _LanguageRun(this.hostId, this.query);

  final String hostId;
  final MobileLanguageNavigationQuery query;
  MobileRuntimeClient? client;
  bool sent = false;
  bool allowsCoveredRoute = false;
}

class _WorkspaceTextEditorScreenState
    extends ConsumerState<WorkspaceTextEditorScreen>
    with WidgetsBindingObserver {
  static final Logger _logger = Logger('WorkspaceTextEditor');
  late final MobileWorkspaceSyntaxController _editor;
  late TextEditingValue _observedDraft;
  late String _baselineText = widget.originalText;
  late String _baselineSha256 = widget.originalSha256;
  final _editorFocus = FocusNode();
  final _searchFocus = FocusNode();
  final _undo = UndoHistoryController();
  final _codeField = GlobalKey<MobileWorkspaceCodeFieldState>();
  bool _navigating = false;
  _LanguageRun? _languageRun;
  bool _findOpen = false;
  bool _saving = false;
  bool _discarding = false;
  bool _confirmingDiscard = false;
  bool _confirmingSave = false;
  late bool _autosaveBlocked = widget.initialAutosaveBlocked;
  final _autosave = MobileEditorAutosaveScheduler();
  bool _routeCurrent = false;
  bool _appActive = true;
  bool _showDiffReference = true;
  late bool _restorePending = widget.validateRestoreSnapshot != null;
  bool _referenceFitsInline = false;
  MobileGitPatchViewport? _referenceViewport;

  bool get _dirty => _editor.text != _baselineText;

  @override
  void initState() {
    super.initState();
    if (widget.diffReference case final diff?) {
      final lines = MobileGitPatchLayouts.forPatch(
        diff.patch,
        snapshot: diff,
      ).lines;
      final line = widget.diffReferenceLine;
      final row = line == null
          ? 0
          : lines.indexWhere((item) => item.newLineNumber == line);
      _referenceViewport = (
        mode: .unified,
        changesOnly: false,
        query: '',
        match: 0,
        rowOffset: row < 0 ? 0.0 : row.toDouble(),
        horizontalOffset: 0.0,
        splitOffset: 0.0,
      );
    }
    _editor = MobileWorkspaceSyntaxController(
      path: widget.relativePath,
      text: widget.initialDraft?.text ?? widget.originalText,
    );
    final initial = widget.initialDraft?.selection ?? widget.initialSelection;
    _editor.selection =
        initial != null && initial.isValid && initial.end <= _editor.text.length
        ? initial
        : const TextSelection.collapsed(offset: 0);
    if (initial != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        _revealSelection();
        WidgetsBinding.instance.scheduleFrame();
      });
    }
    _observedDraft = _editor.value;
    _editor.addListener(_draftChanged);
    ref.listenManual(mobileEditorThemeControllerProvider, (_, next) {
      _editor.themeName = next.value ?? mobileEditorSystemTheme;
    }, fireImmediately: true);
    final lifecycle = WidgetsBinding.instance.lifecycleState;
    _appActive = lifecycle == null || lifecycle == AppLifecycleState.resumed;
    WidgetsBinding.instance.addObserver(this);
    ref.listenManual(mobileEditorAutosaveControllerProvider, (_, _) {
      _scheduleAutosave();
    }, fireImmediately: true);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final current = ModalRoute.of(context)?.isCurrent ?? true;
    if (_routeCurrent != current) {
      _routeCurrent = current;
      if (!current && _languageRun?.allowsCoveredRoute == false) {
        _cancelLanguageNavigation(rebuild: false);
      }
      _scheduleAutosave();
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _appActive = state == AppLifecycleState.resumed;
    if (!_appActive) _cancelLanguageNavigation();
    _scheduleAutosave();
  }

  void _draftChanged() {
    if (!mounted || _observedDraft == _editor.value) return;
    final textChanged = _observedDraft.text != _editor.text;
    final compositionChanged =
        mobileWorkspaceEditorComposing(_observedDraft) !=
        mobileWorkspaceEditorComposing(_editor.value);
    _observedDraft = _editor.value;
    final run = _languageRun;
    if (run != null && !_matchesLanguageDraft(run)) {
      _cancelLanguageNavigation();
    }
    if (textChanged) setState(() {});
    _publishDraft();
    if (textChanged || compositionChanged) _scheduleAutosave();
  }

  void _publishDraft() {
    if (widget.embedded) {
      widget.onDraftChanged?.call(
        _dirty
            ? (
                originalText: _baselineText,
                originalSha256: _baselineSha256,
                value: _editor.value.copyWith(composing: TextRange.empty),
                autosaveBlocked: _autosaveBlocked,
              )
            : null,
      );
    }
  }

  bool get _canAutosave =>
      mounted &&
      _dirty &&
      !_saving &&
      !_confirmingSave &&
      !_confirmingDiscard &&
      _languageRun == null &&
      !_autosaveBlocked &&
      _appActive &&
      _routeCurrent &&
      !mobileWorkspaceEditorComposing(_editor.value);

  void _scheduleAutosave() {
    _autosave.cancel();
    if (!_canAutosave) return;
    final settings = ref.read(mobileEditorAutosaveControllerProvider);
    if (settings is! AsyncData ||
        settings.isLoading ||
        settings.value?.enabled != true) {
      return;
    }
    _autosave.schedule(
      Duration(seconds: settings.requireValue.delaySeconds),
      () {
        if (!_canAutosave || ModalRoute.of(context)?.isCurrent == false) return;
        final current = ref.read(mobileEditorAutosaveControllerProvider);
        if (current is! AsyncData ||
            current.isLoading ||
            current.value?.enabled != true) {
          return;
        }
        unawaited(_persist(automatic: true));
      },
    );
  }

  void _toggleFind() {
    if (_saving) return;
    if (!_findOpen) {
      _openFind();
    } else {
      setState(() => _findOpen = false);
      _editor.selectionOccurrencesEnabled = true;
      _editorFocus.requestFocus();
    }
  }

  void _openFind() {
    if (_saving) return;
    if (!_findOpen) {
      _editor.selectionOccurrencesEnabled = false;
      setState(() => _findOpen = true);
    }
    _searchFocus.requestFocus();
  }

  void _revealSelection() => _codeField.currentState?.revealSelection();

  bool get _canEdit =>
      !_saving && !mobileWorkspaceEditorComposing(_editor.value);

  void _smartEdit(TextEditingValue? Function(TextEditingValue) plan) {
    if (!_canEdit) return;
    try {
      final changed = plan(_editor.value);
      if (changed == null) return;
      _editor.value = changed;
      _editorFocus.requestFocus();
      _revealSelection();
    } on FormatException catch (error) {
      _showError(error.message);
    }
  }

  void _newLine() => _smartEdit(newIndentedMobileWorkspaceLine);

  void _toggleComment() => _smartEdit(
    (value) => toggleMobileWorkspaceComment(value, path: widget.relativePath),
  );

  KeyEventResult _smartKey(FocusNode node, KeyEvent event) {
    if (!_canEdit || (event is! KeyDownEvent && event is! KeyRepeatEvent)) {
      return KeyEventResult.ignored;
    }
    final keyboard = HardwareKeyboard.instance;
    if (event.logicalKey == LogicalKeyboardKey.enter &&
        !keyboard.isControlPressed &&
        !keyboard.isMetaPressed &&
        !keyboard.isAltPressed &&
        !keyboard.isShiftPressed) {
      _newLine();
      return KeyEventResult.handled;
    }
    if (event.logicalKey == LogicalKeyboardKey.slash &&
        (keyboard.isControlPressed || keyboard.isMetaPressed) &&
        !keyboard.isAltPressed &&
        !keyboard.isShiftPressed &&
        mobileWorkspaceCommentSyntax(widget.relativePath) != null) {
      _toggleComment();
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  Future<void> _openOutline() async {
    final language = mobileWorkspaceOutlineLanguage(widget.relativePath);
    if (language == null || !_canEdit || _navigating || _languageRun != null) {
      return;
    }
    _navigating = true;
    final snapshot = _editor.text;
    try {
      final symbol = await showModalBottomSheet<MobileOutlineSymbol>(
        context: context,
        isScrollControlled: true,
        builder: (_) => MobileWorkspaceOutlineSheet(
          request: (text: snapshot, language: language),
        ),
      );
      if (!mounted || symbol == null || !_canEdit) return;
      if (_editor.text != snapshot ||
          symbol.offset < 0 ||
          symbol.offset + symbol.name.length > snapshot.length ||
          snapshot.substring(
                symbol.offset,
                symbol.offset + symbol.name.length,
              ) !=
              symbol.name) {
        _showError('The draft changed. Reopen the outline.');
        return;
      }
      _editor.selection = TextSelection(
        baseOffset: symbol.offset,
        extentOffset: symbol.offset + symbol.name.length,
      );
      _editorFocus.requestFocus();
      _revealSelection();
    } finally {
      _navigating = false;
    }
  }

  void _indent({required bool outdent}) {
    if (!_canEdit) return;
    try {
      final changed = indentMobileWorkspaceDraft(
        _editor.value,
        outdent: outdent,
        tabSize:
            ref.read(mobileEditorTabSizeControllerProvider).value ??
            defaultMobileEditorTabSize,
      );
      if (changed == null) return;
      _editor.value = changed;
      _editorFocus.requestFocus();
      _revealSelection();
    } on FormatException catch (error) {
      _showError(error.message);
    }
  }

  void _undoEdit({required bool redo}) {
    if (!_canEdit) return;
    if (redo) {
      _undo.redo();
    } else {
      _undo.undo();
    }
    _editorFocus.requestFocus();
    _revealSelection();
  }

  Future<void> _goToLine() async {
    if (!_canEdit || _navigating || _languageRun != null) return;
    _navigating = true;
    try {
      final selection = _editor.selection;
      final line = await showDialog<int>(
        context: context,
        builder: (_) => MobileWorkspaceGoToLineDialog(
          lineCount: _editor.lineIndex.starts.length,
          currentLine:
              _editor.lineIndex.lineAt(
                selection.isValid ? selection.extentOffset : 0,
              ) +
              1,
        ),
      );
      if (line == null || !mounted || !_canEdit) return;
      final offset = mobileWorkspaceLineOffset(_editor.lineIndex, line);
      if (offset == null) {
        _showError('The requested line no longer exists.');
        return;
      }
      _editor.selection = TextSelection.collapsed(offset: offset);
      _editorFocus.requestFocus();
      _revealSelection();
    } finally {
      _navigating = false;
    }
  }

  void _editorCommand(_EditorCommand command) {
    switch (command) {
      case _EditorCommand.undo:
        _undoEdit(redo: false);
      case _EditorCommand.redo:
        _undoEdit(redo: true);
      case _EditorCommand.indent:
        _indent(outdent: false);
      case _EditorCommand.outdent:
        _indent(outdent: true);
      case _EditorCommand.goToLine:
        _goToLine();
      case _EditorCommand.newLine:
        _newLine();
      case _EditorCommand.comment:
        _toggleComment();
      case _EditorCommand.outline:
        _openOutline();
    }
  }

  @override
  void dispose() {
    // Cancellation uses the already-captured client, not the provider after
    // the editor has been detached.
    _cancelLanguageNavigation(rebuild: false);
    WidgetsBinding.instance.removeObserver(this);
    _autosave.dispose();
    _editor.removeListener(_draftChanged);
    _editor.dispose();
    _editorFocus.dispose();
    _searchFocus.dispose();
    _undo.dispose();
    super.dispose();
  }

  bool _matchesLanguageDraft(_LanguageRun run) =>
      widget.hostId == run.hostId &&
      widget.workspaceId == run.query.workspaceId &&
      widget.relativePath == run.query.relativePath &&
      _baselineSha256 == run.query.expectedSha256 &&
      _editor.text == run.query.text &&
      _editor.selection.isValid &&
      _editor.selection.extentOffset == run.query.caretUtf16 &&
      !mobileWorkspaceEditorComposing(_editor.value);

  bool _languageCurrent(_LanguageRun run) {
    if (!mounted ||
        !identical(_languageRun, run) ||
        !_appActive ||
        _saving ||
        _confirmingSave ||
        _confirmingDiscard ||
        !_matchesLanguageDraft(run) ||
        ModalRoute.of(context)?.isCurrent == false) {
      return false;
    }
    final client = run.client;
    if (client == null) return true;
    final connection = ref.read(hostConnectionControllerProvider(run.hostId));
    return connection is AsyncData &&
        !connection.isLoading &&
        identical(connection.value, client);
  }

  void _cancelLanguageRequest(_LanguageRun run) {
    final client = run.client;
    if (!run.sent || client == null) return;
    run.sent = false;
    // Locally obsolete results are rejected even when the disconnected
    // Host cannot acknowledge cancellation.
    unawaited(() async {
      try {
        await client.cancelWorkspaceLanguage(run.query.requestToken);
      } on Object {
        _logger.fine('Language navigation cancellation not acknowledged');
      }
    }());
  }

  void _cancelLanguageNavigation({bool rebuild = true}) {
    final run = _languageRun;
    if (run == null) return;
    _languageRun = null;
    _cancelLanguageRequest(run);
    if (mounted && rebuild) {
      setState(() {});
      _scheduleAutosave();
    }
  }

  bool get _canStartLanguageNavigation =>
      _canEdit &&
      !_navigating &&
      _languageRun == null &&
      _appActive &&
      !_confirmingSave &&
      !_confirmingDiscard &&
      _editor.selection.isValid &&
      mobileNavigationCaret(_editor.text, _editor.selection.extentOffset);

  Future<void> _navigateLanguage(MobileLanguageNavigationKind kind) async {
    if (!_canStartLanguageNavigation) return;
    final language = mobileNavigationLanguage(widget.relativePath);
    if (language == null) return;
    final query = MobileLanguageNavigationQuery(
      workspaceId: widget.workspaceId,
      requestToken: newMobileNavigationToken(),
      relativePath: widget.relativePath,
      expectedSha256: _baselineSha256,
      text: _editor.text,
      caretUtf16: _editor.selection.extentOffset,
      kind: kind,
    );
    try {
      query.validate();
    } on FormatException {
      _showError(
        'Language navigation requires a valid UTF-8 draft under 256 KiB and a valid caret.',
      );
      return;
    }
    final run = _LanguageRun(widget.hostId, query);
    setState(() => _languageRun = run);
    _autosave.cancel();
    final provider = hostConnectionControllerProvider(run.hostId);
    // Keep the exact connection alive during a query, even for a standalone
    // editor route. A reconnection never adopts an earlier result.
    final subscription = ref.listenManual(provider, (_, next) {
      if (identical(_languageRun, run) &&
          run.client != null &&
          (next is! AsyncData ||
              next.isLoading ||
              !identical(next.value, run.client))) {
        _cancelLanguageNavigation();
      }
    });
    try {
      final client = await ref.read(provider.future);
      if (!_languageCurrent(run)) return;
      run.client = client;
      if (!_languageCurrent(run)) return;
      if (!client.supportsLanguageNavigation) {
        _showError('Update the paired Host for language navigation.');
        return;
      }
      final enabled = await client.loadLanguageNavigationStatus(
        query.workspaceId,
      );
      if (!_languageCurrent(run)) return;
      if (!enabled.contains(language)) {
        _showError(
          'Language navigation is not approved for this language on the Host.',
        );
        return;
      }
      run.sent = true;
      final result = await client.navigateWorkspaceLanguage(query);
      run.sent = false;
      if (!mounted || !_languageCurrent(run)) return;
      if (result.locations.isEmpty) {
        _showError(
          result.incomplete
              ? 'No verified locations. The Host returned partial results.'
              : 'No language navigation locations found.',
        );
        return;
      }
      MobileLanguageLocation? location;
      if (kind == MobileLanguageNavigationKind.references ||
          result.locations.length != 1 ||
          result.incomplete) {
        setState(() => run.allowsCoveredRoute = true);
        location = await showModalBottomSheet<MobileLanguageLocation>(
          context: context,
          isScrollControlled: true,
          builder: (_) =>
              MobileLanguageNavigationSheet(kind: kind, result: result),
        );
        if (mounted && identical(_languageRun, run)) {
          setState(() => run.allowsCoveredRoute = false);
        }
      } else {
        location = result.locations.single;
      }
      if (!_languageCurrent(run) || location == null) return;
      if (location.relativePath == query.relativePath) {
        final offset = location.offsetIn(_editor.text);
        if (offset == null) {
          _showError('The draft changed. Run language navigation again.');
          return;
        }
        // End the request before moving the caret: a selection change is
        // otherwise treated as an obsolete outstanding query.
        _cancelLanguageNavigation();
        _editor.selection = TextSelection.collapsed(offset: offset);
        _editorFocus.requestFocus();
        _revealSelection();
      } else {
        await _openLanguageTarget(run, client, location);
      }
    } on Object catch (error) {
      // Source text and tool paths must not enter logs or the error UI.
      _logger.fine('Language navigation failed: ${error.runtimeType}');
      if (_languageCurrent(run)) {
        _showError(
          error is MobileRuntimeConflictException &&
                  error.code == 'language_navigation_disabled'
              ? 'Language navigation is not approved on the Host.'
              : 'Language navigation failed or became stale. Refresh and retry.',
        );
      }
    } finally {
      _cancelLanguageRequest(run);
      subscription.close();
      if (mounted && identical(_languageRun, run)) {
        setState(() => _languageRun = null);
        _scheduleAutosave();
      }
    }
  }

  Future<void> _openLanguageTarget(
    _LanguageRun run,
    MobileRuntimeClient client,
    MobileLanguageLocation location,
  ) async {
    final path = location.relativePath;
    if (widget.navigationTargetBlocked?.call(path) == true ||
        path.toLowerCase() == widget.relativePath.toLowerCase()) {
      _showError(
        'The target already has an open editor or draft. Return to that editor first.',
      );
      return;
    }
    final preview = await loadWorkspaceTextPreview(
      (offset, length) => client.readWorkspaceFile(
        workspaceId: run.query.workspaceId,
        relativePath: path,
        offset: offset,
        length: length,
      ),
      maxBytes: maxMobileLanguageDocumentBytes,
    );
    if (!mounted || !_languageCurrent(run)) return;
    final offset = location.offsetIn(preview.text);
    if (!preview.isText ||
        preview.truncated ||
        preview.relativePath != path ||
        preview.originalSha256 != location.sha256 ||
        offset == null) {
      _showError('The target file changed. Run language navigation again.');
      return;
    }
    if (!client.supportsWorkspaceTextEdit ||
        widget.navigationTargetBlocked?.call(path) == true) {
      _showError(
        'The target editor is unavailable or already has an unsaved draft.',
      );
      return;
    }
    final cache = ref.read(mobileWorkspaceBrowseCacheProvider);
    final inheritedBlock = widget.navigationTargetBlocked;
    final sourcePath = widget.relativePath.toLowerCase();
    setState(() => run.allowsCoveredRoute = true);
    await Navigator.of(context).push<bool>(
      MaterialPageRoute<bool>(
        builder: (_) => WorkspaceTextEditorScreen(
          hostId: run.hostId,
          workspaceId: run.query.workspaceId,
          relativePath: path,
          originalText: preview.text,
          originalSha256: location.sha256,
          expectedClient: widget.expectedClient == null ? null : client,
          initialSelection: TextSelection.collapsed(offset: offset),
          navigationTargetBlocked: (candidate) =>
              candidate.toLowerCase() == sourcePath ||
              inheritedBlock?.call(candidate) == true,
          onSaved: () =>
              cache.invalidateWorkspace(run.hostId, run.query.workspaceId),
        ),
      ),
    );
    if (mounted && identical(_languageRun, run)) {
      setState(() => run.allowsCoveredRoute = false);
    }
  }

  Future<void> _save() async {
    if (_saving || !_dirty || _confirmingSave || _confirmingDiscard) return;
    _cancelLanguageNavigation();
    if (utf8.encode(_editor.text).length > maxMobileWorkspaceTextEditBytes) {
      _showError('Edits must remain below 256 KiB.');
      return;
    }
    _confirmingSave = true;
    _autosave.cancel();
    final bool? confirmed;
    try {
      confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: const MobileText('Save changes to host?'),
          content: MobileText(
            'Save {path}? If another agent or editor changed the file, saving will be refused.',
            values: {'path': widget.relativePath},
          ),
          actions: <Widget>[
            TextButton(
              onPressed: () => Navigator.of(context).pop(false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.of(context).pop(true),
              child: const MobileText('Save'),
            ),
          ],
        ),
      );
    } finally {
      _confirmingSave = false;
    }
    if (!mounted) return;
    if (confirmed != true) {
      _scheduleAutosave();
      return;
    }
    await _persist(automatic: false);
  }

  Future<void> _persist({required bool automatic}) async {
    if (!mounted ||
        _saving ||
        !_dirty ||
        mobileWorkspaceEditorComposing(_editor.value) ||
        (automatic && !_canAutosave)) {
      return;
    }
    _autosave.cancel();
    if (utf8.encode(_editor.text).length > maxMobileWorkspaceTextEditBytes) {
      if (automatic) _pauseAutosave();
      _showError('Edits must remain below 256 KiB.');
      return;
    }
    final submitted = _editor.text;
    final workspaceId = widget.workspaceId;
    final expectedSha256 = _baselineSha256;
    final path = widget.relativePath;
    final embedded = widget.embedded;
    final onSavingChanged = widget.onSavingChanged;
    setState(() => _saving = true);
    onSavingChanged?.call(true);
    try {
      final provider = hostConnectionControllerProvider(widget.hostId);
      final MobileRuntimeClient client;
      if (widget.expectedClient case final expected?) {
        final connection = ref.read(provider);
        if (connection is! AsyncData ||
            connection.isLoading ||
            !identical(connection.value, expected) ||
            widget.navigationTargetBlocked?.call(path) == true) {
          throw StateError(
            'The diff editor connection or file scope changed. Copy your draft and reopen the diff.',
          );
        }
        client = expected;
      } else if (automatic) {
        final connection = ref.read(provider);
        if (connection is! AsyncData ||
            connection.isLoading ||
            connection.value == null) {
          throw StateError(
            'Host is not connected. Autosave paused; use Save to retry.',
          );
        }
        client = connection.requireValue;
        if (!client.supportsWorkspaceTextEdit) {
          throw UnsupportedError('Host does not support text edits.');
        }
      } else {
        client = await ref.read(provider.future);
      }
      if (!mounted) return;
      if (!client.supportsWorkspaceTextEdit) {
        throw UnsupportedError('Host does not support text edits.');
      }
      if (_restorePending) {
        if (automatic) {
          throw StateError('Review and save the restoration manually.');
        }
        await widget.validateRestoreSnapshot!();
        if (!mounted) return;
        final connection = ref.read(provider);
        if (connection is! AsyncData ||
            connection.isLoading ||
            !identical(connection.value, client) ||
            widget.navigationTargetBlocked?.call(path) == true) {
          throw StateError('The restoration connection or file scope changed.');
        }
      }
      final result = await client.saveWorkspaceText(
        workspaceId: workspaceId,
        relativePath: path,
        expectedSha256: expectedSha256,
        text: submitted,
      );
      final bytes = utf8.encode(submitted);
      if (result.relativePath != path ||
          result.sha256 != crypto.sha256.convert(bytes).toString() ||
          result.sizeBytes != bytes.length) {
        throw StateError('Host did not confirm the exact saved file.');
      }
      if (!mounted) return;
      setState(() {
        _baselineText = submitted;
        _baselineSha256 = result.sha256;
        _autosaveBlocked = false;
        _restorePending = false;
      });
      // A late IME commit remains a dirty draft against the verified baseline.
      _publishDraft();
      widget.onSaved?.call();
      if (!embedded && !automatic && !_dirty) {
        setState(() => _discarding = true);
        Navigator.of(context).pop(true);
      } else if (!automatic) {
        _showError('File saved');
      }
    } on MobileRuntimeConflictException catch (error, trace) {
      _logger.warning('Concurrent workspace edit detected', error, trace);
      if (mounted) {
        _pauseAutosave();
        _showError(
          'This file changed on the host. Copy your draft and reopen it before saving.',
        );
      }
    } on Object catch (error, trace) {
      _logger.warning('Could not save mobile text edit', error, trace);
      if (mounted) {
        _pauseAutosave();
        _showError(
          'Could not save text changes. Autosave is paused. Use Save to retry.',
        );
      }
    } finally {
      onSavingChanged?.call(false);
      if (mounted) {
        setState(() => _saving = false);
        _scheduleAutosave();
      }
    }
  }

  void _pauseAutosave() {
    _autosave.cancel();
    setState(() => _autosaveBlocked = true);
    _publishDraft();
  }

  void _showError(String message) {
    ScaffoldMessenger.of(context)
        .showSnackBar(SnackBar(content: Text(mobileText(context, message))));
  }

  Future<void> _confirmDiscard() async {
    if (_saving || _confirmingDiscard || _confirmingSave || !mounted) return;
    _cancelLanguageNavigation();
    _confirmingDiscard = true;
    _autosave.cancel();
    try {
      final discard = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: const MobileText('Discard edits?'),
          content: const MobileText('Unsaved changes will be lost.'),
          actions: <Widget>[
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const MobileText('Keep editing'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: const MobileText('Discard'),
            ),
          ],
        ),
      );
      if (discard == true &&
          mounted &&
          ModalRoute.of(context)?.isCurrent == true) {
        if (widget.embedded) {
          _autosaveBlocked = false;
          _editor.value = TextEditingValue(
            text: _baselineText,
            selection: const TextSelection.collapsed(offset: 0),
          );
        } else {
          setState(() => _discarding = true);
          Navigator.of(context).pop(false);
        }
      }
    } finally {
      _confirmingDiscard = false;
      if (mounted) _scheduleAutosave();
    }
  }

  @override
  Widget build(BuildContext context) {
    ref.watch(mobileEditorTabSizeControllerProvider);
    ref.watch(mobileEditorThemeControllerProvider);
    return _buildEditor(context);
  }

  void _toggleDiffReference() {
    final diff = widget.diffReference;
    if (diff == null) return;
    if (_referenceFitsInline) {
      setState(() => _showDiffReference = !_showDiffReference);
      return;
    }
    unawaited(
      showModalBottomSheet<void>(
        context: context,
        useSafeArea: true,
        isScrollControlled: true,
        builder: (context) => FractionallySizedBox(
          heightFactor: .80,
          child: Column(
            children: [
              Padding(
                padding: AleraTokens.contentPadding,
                child: Row(
                  children: [
                    const Expanded(
                      child: MobileText('Original diff · read-only snapshot'),
                    ),
                    IconButton(
                      tooltip: mobileText(context, 'Close original diff'),
                      icon: const Icon(Icons.close),
                      onPressed: () => Navigator.pop(context),
                    ),
                  ],
                ),
              ),
              Expanded(
                child: MobileGitPatchView(
                  patch: diff.patch,
                  snapshot: diff,
                  truncated: diff.truncated,
                  referenceOnly: true,
                  initialViewport: _referenceViewport,
                  onViewportChanged: (viewport) =>
                      _referenceViewport = viewport,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _buildEditor(BuildContext context) => PopScope(
    canPop: widget.embedded || _discarding || (!_saving && !_dirty),
    onPopInvokedWithResult: (didPop, _) {
      if (!widget.embedded && !didPop && mounted && !_saving) _confirmDiscard();
    },
    child: Scaffold(
      primary: !widget.embedded,
      appBar: AppBar(
        primary: !widget.embedded,
        automaticallyImplyLeading: !widget.embedded,
        title: MobileText(
          widget.diffReference == null ? 'Edit {path}' : 'Edit diff: {path}',
          values: {'path': widget.relativePath},
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
        ),
        actions: <Widget>[
          if (widget.diffReference != null)
            IconButton(
              tooltip: mobileText(context, 'Original diff reference'),
              icon: const Icon(Icons.difference_outlined),
              isSelected: _showDiffReference,
              onPressed: _toggleDiffReference,
            ),
          if (_editor.syntaxSupported)
            IconButton(
              tooltip: mobileText(context, 'Syntax highlighting'),
              isSelected: _editor.highlightEnabled,
              icon: const Icon(Icons.code),
              onPressed: _saving
                  ? null
                  : () => setState(
                      () =>
                          _editor.highlightEnabled = !_editor.highlightEnabled,
                    ),
            ),
          IconButton(
            tooltip: mobileText(context, 'Find and replace'),
            isSelected: _findOpen,
            icon: const Icon(Icons.search),
            onPressed: _saving ? null : _toggleFind,
          ),
          if (widget.embedded && _dirty && !_saving)
            IconButton(
              tooltip: mobileText(context, 'Discard edits'),
              icon: const Icon(Icons.undo_outlined),
              onPressed: _confirmDiscard,
            ),
          if (_saving)
            const Padding(
              padding: AleraTokens.contentPadding,
              child: CircularProgressIndicator(),
            )
          else
            IconButton(
              tooltip: mobileText(context, 'Save file'),
              icon: const Icon(Icons.save_outlined),
              onPressed: _dirty ? _save : null,
            ),
        ],
        bottom: PreferredSize(
          preferredSize: const Size.fromHeight(AleraTokens.minTapTarget),
          child: SizedBox(
            height: AleraTokens.minTapTarget,
            child: ListenableBuilder(
              listenable: Listenable.merge([_editor, _undo]),
              builder: (context, _) {
                final actions = [
                  (
                    _EditorCommand.undo,
                    'Undo',
                    Icons.undo,
                    _undo.value.canUndo,
                  ),
                  (
                    _EditorCommand.redo,
                    'Redo',
                    Icons.redo,
                    _undo.value.canRedo,
                  ),
                  (
                    _EditorCommand.goToLine,
                    'Go to line',
                    Icons.format_list_numbered,
                    true,
                  ),
                  (
                    _EditorCommand.indent,
                    'Indent',
                    Icons.format_indent_increase,
                    true,
                  ),
                  (
                    _EditorCommand.outdent,
                    'Outdent',
                    Icons.format_indent_decrease,
                    true,
                  ),
                  (
                    _EditorCommand.newLine,
                    'Insert indented newline',
                    Icons.keyboard_return,
                    true,
                  ),
                  if (mobileWorkspaceCommentSyntax(widget.relativePath) != null)
                    (
                      _EditorCommand.comment,
                      'Toggle comment',
                      Icons.comment_outlined,
                      true,
                    ),
                  if (mobileWorkspaceOutlineLanguage(widget.relativePath) !=
                      null)
                    (
                      _EditorCommand.outline,
                      'Local outline',
                      Icons.account_tree_outlined,
                      true,
                    ),
                ];
                return SingleChildScrollView(
                  key: const ValueKey('editor-command-toolbar'),
                  scrollDirection: Axis.horizontal,
                  padding: const EdgeInsets.symmetric(
                    horizontal: AleraTokens.space4,
                  ),
                  child: Row(
                    children: [
                      if (mobileNavigationLanguage(widget.relativePath) != null)
                        if (_languageRun != null)
                          IconButton(
                            tooltip: mobileText(
                              context,
                              'Cancel language navigation',
                            ),
                            icon: const Icon(Icons.cancel_outlined),
                            onPressed: _cancelLanguageNavigation,
                          )
                        else
                          PopupMenuButton<MobileLanguageNavigationKind>(
                            tooltip: mobileText(context, 'Language navigation'),
                            icon: const Icon(Icons.account_tree),
                            enabled: _canStartLanguageNavigation,
                            onSelected: (kind) =>
                                unawaited(_navigateLanguage(kind)),
                            itemBuilder: (_) => [
                              for (final kind
                                  in MobileLanguageNavigationKind.values)
                                PopupMenuItem(
                                  value: kind,
                                  child: MobileText(kind.label),
                                ),
                            ],
                          ),
                      for (final (command, label, icon, enabled) in actions)
                        IconButton(
                          tooltip: mobileText(context, label),
                          constraints: const BoxConstraints.tightFor(
                            width: AleraTokens.minTapTarget,
                            height: AleraTokens.minTapTarget,
                          ),
                          icon: Icon(icon, size: AleraTokens.space20),
                          onPressed: _canEdit && enabled
                              ? () => _editorCommand(command)
                              : null,
                        ),
                    ],
                  ),
                );
              },
            ),
          ),
        ),
      ),
      body: SafeArea(
        child: Padding(
          padding: AleraTokens.contentPadding,
          child: LayoutBuilder(
            builder: (context, constraints) {
              _referenceFitsInline = !_findOpen && constraints.maxHeight >= 300;
              return Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  if (_languageRun?.allowsCoveredRoute == false)
                    const LinearProgressIndicator(),
                  if (!_findOpen || constraints.maxHeight > 180) ...[
                    Text(
                      _dirty && _restorePending
                          ? mobileText(
                              context,
                              '{description} · review and Save manually',
                              {
                                'description':
                                    widget.restoreDraftDescription ??
                                    mobileText(context, 'Restoration draft'),
                              },
                            )
                          : mobileText(
                              context,
                              _dirty && _autosaveBlocked
                                  ? 'Autosave paused · use Save to retry'
                                  : _dirty
                                  ? 'Unsaved changes · conflict protected'
                                  : 'Existing UTF-8 file · 256 KiB maximum · conflict protected',
                            ),
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                    const SizedBox(height: 8),
                  ],
                  if (_findOpen)
                    ConstrainedBox(
                      constraints: BoxConstraints(
                        maxHeight: (constraints.maxHeight * .65).clamp(
                          0.0,
                          240.0,
                        ),
                      ),
                      child: SingleChildScrollView(
                        child: MobileWorkspaceEditorFindBar(
                          editor: _editor,
                          editorFocus: _editorFocus,
                          searchFocus: _searchFocus,
                          revealSelection: _revealSelection,
                          enabled: !_saving,
                          onClose: _toggleFind,
                        ),
                      ),
                    ),
                  if (widget.diffReference case final diff?)
                    if (_showDiffReference && _referenceFitsInline) ...[
                      MobileText(
                        'Original diff · read-only snapshot',
                        style: Theme.of(context).textTheme.labelMedium,
                      ),
                      SizedBox(
                        height: (constraints.maxHeight * .32).clamp(
                          88.0,
                          240.0,
                        ),
                        child: MobileGitPatchView(
                          key: const ValueKey('editor-original-diff'),
                          patch: diff.patch,
                          snapshot: diff,
                          truncated: diff.truncated,
                          referenceOnly: true,
                          initialViewport: _referenceViewport,
                          onViewportChanged: (viewport) =>
                              _referenceViewport = viewport,
                        ),
                      ),
                      const Divider(),
                    ],
                  Expanded(
                    child: CallbackShortcuts(
                      bindings: <ShortcutActivator, VoidCallback>{
                        if (!_saving) ...{
                          const SingleActivator(LogicalKeyboardKey.tab): () =>
                              _indent(outdent: false),
                          const SingleActivator(
                            LogicalKeyboardKey.tab,
                            shift: true,
                          ): () =>
                              _indent(outdent: true),
                          const SingleActivator(
                            LogicalKeyboardKey.keyG,
                            control: true,
                          ): _goToLine,
                          const SingleActivator(
                            LogicalKeyboardKey.keyG,
                            meta: true,
                          ): _goToLine,
                          const SingleActivator(
                            LogicalKeyboardKey.keyF,
                            control: true,
                          ): _openFind,
                          const SingleActivator(
                            LogicalKeyboardKey.keyF,
                            meta: true,
                          ): _openFind,
                          const SingleActivator(
                            LogicalKeyboardKey.keyS,
                            control: true,
                          ): _save,
                          const SingleActivator(
                            LogicalKeyboardKey.keyS,
                            meta: true,
                          ): _save,
                        },
                      },
                      child: Focus(
                        canRequestFocus: false,
                        onKeyEvent: _smartKey,
                        child: MobileWorkspaceCodeField(
                          key: _codeField,
                          controller: _editor,
                          focusNode: _editorFocus,
                          undoController: _undo,
                          readOnly: _saving,
                        ),
                      ),
                    ),
                  ),
                  if (constraints.maxHeight > 180 &&
                      (!_findOpen || constraints.maxHeight > 320))
                    ListenableBuilder(
                      listenable: _editor,
                      builder: (context, _) {
                        final index = _editor.lineIndex;
                        final offset = _editor.selection.isValid
                            ? _editor.selection.extentOffset
                            : 0;
                        final line = index.lineAt(offset);
                        final syntax =
                            _editor.highlightEnabled &&
                                _editor.syntaxSupported &&
                                !_editor.syntaxFits
                            ? ' · ${mobileText(context, 'Large text: plain')}'
                            : '';
                        return Row(
                          children: [
                            Expanded(
                              child: Text(
                                "${mobileText(context, 'Ln {line}, Col {column} · {count} lines', {'line': line + 1, 'column': offset - index.starts[line] + 1, 'count': index.starts.length})}$syntax",
                                key: const ValueKey(
                                  'workspace-editor-position',
                                ),
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: Theme.of(context).textTheme.bodySmall,
                              ),
                            ),
                          ],
                        );
                      },
                    ),
                ],
              );
            },
          ),
        ),
      ),
    ),
  );
}
