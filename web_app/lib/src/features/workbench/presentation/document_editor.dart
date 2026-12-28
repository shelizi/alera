import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/domain/text_editing.dart';
import 'package:alera_web/src/features/workbench/presentation/document_find_bar.dart';
import 'package:alera_web/src/features/workbench/presentation/document_text_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Saves the draft, asking first when the file changed on the Host.
Future<void> saveDocument(
  BuildContext context,
  WidgetRef ref,
  DocumentKey document,
) async {
  final drafts = ref.read(documentDraftsProvider.notifier);
  try {
    if (await drafts.save(document) == .saved || !context.mounted) return;
    final overwrite = await confirmAction(
      context,
      title: 'File Changed on the Host',
      message: context.tr(
        '{path} was changed after you started editing it. Overwriting replaces those changes with your version.',
        {'path': document.path},
      ),
      action: 'Overwrite',
    );
    if (overwrite) await drafts.save(document, overwrite: true);
  } on Object catch (error) {
    if (context.mounted) showError(context, error);
  }
}

/// Reaches the editor from the buttons above it.
class DocumentEditorController {
  final undo = UndoHistoryController();
  _DocumentEditorState? _editor;

  void find({bool replace = false}) => _editor?._find(replace: replace);

  void goTo(int line) => _editor?._goTo(line);

  void askLine() => unawaited(_editor?._askLine());

  /// Where the cursor is. Null without one.
  int? get caret {
    final selection = _editor?._text.selection;
    return selection == null || !selection.isValid
        ? null
        : selection.extentOffset;
  }

  void dispose() => undo.dispose();
}

/// A code editor with line numbers, colors and the usual keys.
class const DocumentEditor({
  super.key,
  required final DocumentKey document,
  required final DocumentDraft draft,
  required final DocumentEditorController controller,

  /// Where to put the cursor, counted from 1.
  final int? line,

  /// Looks up the symbol at the cursor. Null when the Host cannot.
  final ValueChanged<MobileLanguageNavigationKind>? onNavigate,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<DocumentEditor> createState() => _DocumentEditorState();
}

class _DocumentEditorState extends ConsumerState<DocumentEditor> {
  late final _text = DocumentTextController(
    path: widget.document.path,
    text: widget.draft.text,
  );
  final _focus = FocusNode();
  final _findFocus = FocusNode();
  final _field = GlobalKey<MobileWorkspaceCodeFieldState>();
  late final _indent = widget.draft.text.contains('\n\t') ? '\t' : '  ';
  bool _finding = false;
  bool _replacing = false;

  @override
  void initState() {
    super.initState();
    widget.controller._editor = this;
    _text.addListener(_edited);
    if (widget.line case final line?) _goTo(line);
  }

  @override
  void didUpdateWidget(DocumentEditor old) {
    super.didUpdateWidget(old);
    // The Host has a newer version, or the edits were discarded.
    if (widget.draft.text != _text.text) {
      final at = _text.selection.isValid ? _text.selection.start : 0;
      final text = widget.draft.text;
      _text
        ..removeListener(_edited)
        ..value = TextEditingValue(
          text: text,
          selection: .collapsed(offset: at.clamp(0, text.length)),
        )
        ..addListener(_edited);
    }
  }

  @override
  void dispose() {
    if (widget.controller._editor == this) widget.controller._editor = null;
    _focus.dispose();
    _findFocus.dispose();
    _text.dispose();
    super.dispose();
  }

  void _edited() {
    if (_text.text == widget.draft.text) return;
    ref
        .read(documentDraftsProvider.notifier)
        .put(widget.document, widget.draft.withText(_text.text));
  }

  void _goTo(int line) {
    final starts = _text.lineIndex.starts;
    _text.selection = .collapsed(
      offset: starts[(line - 1).clamp(0, starts.length - 1)],
    );
    // The search that led here still has the focus.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _focus.requestFocus();
      _field.currentState?.revealSelection();
    });
  }

  Future<void> _askLine() async {
    final lines = _text.lineIndex.starts.length;
    final line = await askName(
      context,
      title: 'Go to Line',
      label: context.tr('Line, 1 to {count}', {'count': lines}),
      current: '',
      action: 'Go',
      invalid: (text) {
        final line = int.tryParse(text);
        return line == null || line < 1 || line > lines
            ? 'There is no such line.'
            : null;
      },
    );
    if (line != null && mounted) _goTo(int.parse(line));
  }

  void _find({bool replace = false}) {
    setState(() {
      _finding = true;
      _replacing = replace;
    });
    // Autofocus would leave the focus in the text.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _findFocus.requestFocus();
    });
  }

  void _save() => unawaited(saveDocument(context, ref, widget.document));

  void _apply(TextEditingValue? value) {
    if (value == null) return;
    _text.value = value;
    _field.currentState?.revealSelection();
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event is KeyUpEvent || _text.value.composing.isValid) return .ignored;
    final keyboard = HardwareKeyboard.instance;
    final value = _text.value;
    final plain =
        !keyboard.isControlPressed &&
        !keyboard.isMetaPressed &&
        !keyboard.isAltPressed;
    final key = event.logicalKey;
    if (plain && key == .tab) {
      _apply(
        keyboard.isShiftPressed
            ? TextEditing.outdent(value, _indent)
            : TextEditing.indent(value, _indent),
      );
      return .handled;
    }
    if (plain && key == .enter && !keyboard.isShiftPressed) {
      _apply(TextEditing.newLine(value, _indent));
      return .handled;
    }
    return .ignored;
  }

  @override
  Widget build(BuildContext context) {
    void onBoth(
      Map<ShortcutActivator, VoidCallback> bindings,
      LogicalKeyboardKey key,
      VoidCallback action,
    ) {
      bindings[SingleActivator(key, control: true)] = action;
      bindings[SingleActivator(key, meta: true)] = action;
    }

    final bindings = <ShortcutActivator, VoidCallback>{
      const SingleActivator(LogicalKeyboardKey.arrowUp, alt: true): () =>
          _apply(TextEditing.moveLines(_text.value, up: true)),
      const SingleActivator(LogicalKeyboardKey.arrowDown, alt: true): () =>
          _apply(TextEditing.moveLines(_text.value, up: false)),
    };
    if (widget.onNavigate case final navigate?) {
      bindings[const SingleActivator(LogicalKeyboardKey.f12)] = () =>
          navigate(.definition);
      bindings[const SingleActivator(
        LogicalKeyboardKey.f12,
        shift: true,
      )] = () =>
          navigate(.references);
      onBoth(bindings, .f12, () => navigate(.implementation));
    }
    onBoth(bindings, .keyS, _save);
    onBoth(bindings, .keyF, _find);
    onBoth(bindings, .keyH, () => _find(replace: true));
    onBoth(bindings, .keyG, () => unawaited(_askLine()));
    onBoth(
      bindings,
      .slash,
      () => _apply(
        TextEditing.toggleComment(
          _text.value,
          TextEditing.commentMarker(widget.document.path),
        ),
      ),
    );
    final theme = Theme.of(context);
    return CallbackShortcuts(
      bindings: bindings,
      child: Stack(
        fit: .expand,
        children: [
          Theme(
            data: theme.copyWith(
              colorScheme: theme.colorScheme.copyWith(
                outline: Colors.transparent,
                surfaceContainerHighest: Colors.transparent,
                primary: AleraTokens.foreground,
                onSurfaceVariant: AleraTokens.foregroundFaint,
              ),
              textTheme: theme.textTheme.copyWith(
                bodyMedium: theme.textTheme.bodyMedium?.copyWith(fontSize: 12),
              ),
              inputDecorationTheme: const InputDecorationThemeData(
                filled: false,
                enabledBorder: .none,
                focusedBorder: .none,
              ),
            ),
            child: Focus(
              canRequestFocus: false,
              skipTraversal: true,
              onKeyEvent: _key,
              child: MobileWorkspaceCodeField(
                key: _field,
                controller: _text,
                focusNode: _focus,
                undoController: widget.controller.undo,
                readOnly: false,
              ),
            ),
          ),
          if (_finding)
            Positioned(
              top: AleraTokens.space8,
              right: AleraTokens.space16,
              left: AleraTokens.space16,
              child: Align(
                alignment: .topRight,
                child: DocumentFindBar(
                  text: _text,
                  focusNode: _findFocus,
                  replace: _replacing,
                  onReveal: () => _field.currentState?.revealSelection(),
                  onClose: () {
                    setState(() => _finding = false);
                    _text.showMatches(const [], -1);
                    _focus.requestFocus();
                  },
                ),
              ),
            ),
        ],
      ),
    );
  }
}
