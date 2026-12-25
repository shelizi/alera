import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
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
      message:
          '${document.path} was changed after you started editing it. '
          'Overwriting replaces those changes with your version.',
      action: 'Overwrite',
    );
    if (overwrite) await drafts.save(document, overwrite: true);
  } on Object catch (error) {
    if (context.mounted) showError(context, error);
  }
}

class const DocumentEditor({
  super.key,
  required final DocumentKey document,
  required final DocumentDraft draft,

  /// Where to put the cursor, counted from 1.
  final int? line,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<DocumentEditor> createState() => _DocumentEditorState();
}

class _DocumentEditorState extends ConsumerState<DocumentEditor> {
  late final _text = MobileWorkspaceSyntaxController(
    path: widget.document.path,
    text: widget.draft.text,
  );
  final _focus = FocusNode();
  late final _indent = widget.draft.text.contains('\n\t') ? '\t' : '  ';

  @override
  void initState() {
    super.initState();
    if (widget.line case final line?) _goTo(line);
    _text.addListener(
      () => ref
          .read(documentDraftsProvider.notifier)
          .edit(widget.document, _text.text),
    );
  }

  void _goTo(int line) {
    final starts = MobileWorkspaceLineIndex(_text.text).starts;
    if (line > starts.length) return;
    _text.selection = .collapsed(offset: starts[line - 1]);
    // The search that led here still has the focus.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
  }

  @override
  void dispose() {
    _focus.dispose();
    _text.dispose();
    super.dispose();
  }

  void _save() => unawaited(saveDocument(context, ref, widget.document));

  void _insertIndent() {
    final selection = _text.selection;
    if (!selection.isValid) return;
    _text.value = TextEditingValue(
      text: _text.text.replaceRange(selection.start, selection.end, _indent),
      selection: .collapsed(offset: selection.start + _indent.length),
    );
  }

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {
      const SingleActivator(LogicalKeyboardKey.keyS, control: true): _save,
      const SingleActivator(LogicalKeyboardKey.keyS, meta: true): _save,
      const SingleActivator(LogicalKeyboardKey.tab): _insertIndent,
    },
    child: TextField(
      controller: _text,
      focusNode: _focus,
      autofocus: true,
      expands: true,
      maxLines: null,
      textAlignVertical: .top,
      style: AleraTokens.monoStyle,
      autocorrect: false,
      enableSuggestions: false,
      decoration: const InputDecoration(
        filled: false,
        border: .none,
        enabledBorder: .none,
        focusedBorder: .none,
        contentPadding: EdgeInsets.all(AleraTokens.space12),
      ),
    ),
  );
}
