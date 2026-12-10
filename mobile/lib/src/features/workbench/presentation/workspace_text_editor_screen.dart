import 'dart:convert';

import 'package:crypto/crypto.dart' as crypto;

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_editor_actions.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_smart_edit.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_outline.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_editor_find_bar.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_code_field.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_go_to_line_dialog.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_outline_sheet.dart';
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
    this.onDraftChanged,
    this.onSavingChanged,
  });

  final String hostId;
  final String workspaceId;
  final String relativePath;
  final String originalText;
  final String originalSha256;
  final TextSelection? initialSelection;
  final bool embedded;
  final TextEditingValue? initialDraft;
  final ValueChanged<MobileWorkspaceEditorDraft?>? onDraftChanged;
  final ValueChanged<bool>? onSavingChanged;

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

class _WorkspaceTextEditorScreenState
    extends ConsumerState<WorkspaceTextEditorScreen> {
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
  bool _findOpen = false;
  bool _saving = false;
  bool _discarding = false;
  bool _confirmingDiscard = false;

  bool get _dirty => _editor.text != _baselineText;

  @override
  void initState() {
    super.initState();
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
  }

  void _draftChanged() {
    if (!mounted || _observedDraft == _editor.value) return;
    final textChanged = _observedDraft.text != _editor.text;
    _observedDraft = _editor.value;
    if (textChanged) setState(() {});
    if (widget.embedded) {
      widget.onDraftChanged?.call(
        _dirty
            ? (
                originalText: _baselineText,
                originalSha256: _baselineSha256,
                value: _editor.value.copyWith(composing: TextRange.empty),
              )
            : null,
      );
    }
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
    if (language == null || !_canEdit || _navigating) return;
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
    if (!_canEdit || _navigating) return;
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
    _editor.removeListener(_draftChanged);
    _editor.dispose();
    _editorFocus.dispose();
    _searchFocus.dispose();
    _undo.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    if (_saving || !_dirty) return;
    if (utf8.encode(_editor.text).length > maxMobileWorkspaceTextEditBytes) {
      _showError('Edits must remain below 256 KiB.');
      return;
    }
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Save changes to host?'),
        content: Text(
          'Save ${widget.relativePath}? If another agent or editor changed the file, saving will be refused.',
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: const Text('Save'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted || _saving || !_dirty) return;
    final submitted = _editor.text;
    final workspaceId = widget.workspaceId;
    final expectedSha256 = _baselineSha256;
    final path = widget.relativePath;
    final embedded = widget.embedded;
    final onDraftChanged = widget.onDraftChanged;
    final onSavingChanged = widget.onSavingChanged;
    setState(() => _saving = true);
    onSavingChanged?.call(true);
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!mounted) return;
      final result = await client.saveWorkspaceText(
        workspaceId: workspaceId,
        relativePath: path,
        expectedSha256: expectedSha256,
        text: submitted,
      );
      if (embedded) {
        final bytes = utf8.encode(submitted);
        if (result.relativePath != path ||
            result.sha256 != crypto.sha256.convert(bytes).toString() ||
            result.sizeBytes != bytes.length) {
          throw StateError('Host did not confirm the exact saved file.');
        }
        if (mounted) {
          setState(() {
            _baselineText = submitted;
            _baselineSha256 = result.sha256;
          });
        }
        // Preserve a last input-method commit that arrived while the save
        // was pending, using the newly verified baseline.
        onDraftChanged?.call(
          mounted && _dirty
              ? (
                  originalText: submitted,
                  originalSha256: result.sha256,
                  value: _editor.value.copyWith(composing: TextRange.empty),
                )
              : null,
        );
        if (mounted) _showError('File saved');
      } else {
        if (!mounted) return;
        setState(() => _discarding = true);
        Navigator.of(context).pop(true);
      }
    } on MobileRuntimeConflictException catch (error, trace) {
      _logger.warning('Concurrent workspace edit detected', error, trace);
      if (mounted) {
        _showError(
          'This file changed on the host. Copy your draft and reopen it before saving.',
        );
      }
    } on Object catch (error, trace) {
      _logger.warning('Could not save mobile text edit', error, trace);
      if (mounted) _showError('Save failed: $error');
    } finally {
      onSavingChanged?.call(false);
      if (mounted) setState(() => _saving = false);
    }
  }

  void _showError(String message) {
    ScaffoldMessenger.of(context)
        .showSnackBar(SnackBar(content: Text(message)));
  }

  Future<void> _confirmDiscard() async {
    if (_saving || _confirmingDiscard || !mounted) return;
    _confirmingDiscard = true;
    try {
      final discard = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: const Text('Discard edits?'),
          content: const Text('Unsaved changes will be lost.'),
          actions: <Widget>[
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const Text('Keep editing'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: const Text('Discard'),
            ),
          ],
        ),
      );
      if (discard == true &&
          mounted &&
          ModalRoute.of(context)?.isCurrent == true) {
        if (widget.embedded) {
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
    }
  }

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: widget.embedded || _discarding || (!_saving && !_dirty),
    onPopInvokedWithResult: (didPop, _) {
      if (!widget.embedded && !didPop && mounted && !_saving) _confirmDiscard();
    },
    child: Scaffold(
      primary: !widget.embedded,
      appBar: AppBar(
        primary: !widget.embedded,
        automaticallyImplyLeading: !widget.embedded,
        title: Text(
          'Edit ${widget.relativePath}',
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
        ),
        actions: <Widget>[
          if (_editor.syntaxSupported)
            IconButton(
              tooltip: 'Syntax highlighting',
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
            tooltip: 'Find and replace',
            isSelected: _findOpen,
            icon: const Icon(Icons.search),
            onPressed: _saving ? null : _toggleFind,
          ),
          if (widget.embedded && _dirty && !_saving)
            IconButton(
              tooltip: 'Discard edits',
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
              tooltip: 'Save file',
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
                      for (final (command, label, icon, enabled) in actions)
                        IconButton(
                          tooltip: label,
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
            builder: (context, constraints) => Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                if (!_findOpen || constraints.maxHeight > 180) ...[
                  Text(
                    widget.embedded && _dirty
                        ? 'Unsaved changes · conflict protected'
                        : 'Existing UTF-8 file · 256 KiB maximum · conflict protected',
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
                          ? ' · Large text: plain'
                          : '';
                      return Row(
                        children: [
                          Expanded(
                            child: Text(
                              'Ln ${line + 1}, Col ${offset - index.starts[line] + 1} · ${index.starts.length} lines$syntax',
                              key: const ValueKey('workspace-editor-position'),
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
            ),
          ),
        ),
      ),
    ),
  );
}
