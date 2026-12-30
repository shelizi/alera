import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/language_navigation.dart';
import 'package:alera_web/src/features/workbench/application/workspace_blame.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/blame_view.dart';
import 'package:alera_web/src/features/workbench/presentation/changes_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/commit_graph_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/committed_changes_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/document_editor.dart';
import 'package:alera_web/src/features/workbench/presentation/document_text_view.dart';
import 'package:alera_web/src/features/workbench/presentation/file_icon.dart';
import 'package:alera_web/src/features/workbench/presentation/file_history_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:alera_web/src/features/workbench/presentation/image_document.dart';
import 'package:alera_web/src/features/workbench/presentation/pdf_document.dart';
import 'package:alera_web/src/features/workbench/presentation/review_changes_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/command_palette.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// One file of a workspace: its changes, or its text in an editor. Or a list of
/// commits, or all changes of one.
class const DocumentPane({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final WorkbenchDocument document,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => document.isCommitGraph
      ? CommitGraphPane(
          runtimeId: runtimeId,
          workspaceId: workspaceId,
          onOpen: onOpen,
        )
      : document.history
      ? FileHistoryPane(
          runtimeId: runtimeId,
          workspaceId: workspaceId,
          path: document.path,
          onOpen: onOpen,
        )
      : document.review != null
      ? ReviewChangesPane(
          runtimeId: runtimeId,
          workspaceId: workspaceId,
          document: document,
          onOpen: onOpen,
        )
      : document.isWholeCommit
      ? CommittedChangesPane(
          runtimeId: runtimeId,
          workspaceId: workspaceId,
          document: document,
          onOpen: onOpen,
        )
      : document.isFile
      ? _FilePane(
          runtimeId: runtimeId,
          workspaceId: workspaceId,
          document: document,
          onOpen: onOpen,
        )
      : ChangesPane(
          runtimeId: runtimeId,
          workspaceId: workspaceId,
          document: document,
          onOpen: onOpen,
        );
}

/// The band above a document: its path, and what can be done with it.
class const DocumentBar({
  super.key,
  required final String path,
  required final List<Widget> actions,
  final String? detail,
}) extends StatelessWidget {
  // What the path keeps before the buttons have to scroll.
  static const _actionsShare = 0.75;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) => Container(
      height: AleraWebTokens.denseFieldHeight,
      padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
      decoration: const BoxDecoration(
        border: Border(bottom: BorderSide(color: AleraTokens.borderSubtle)),
      ),
      child: Row(
        spacing: AleraTokens.space8,
        children: [
          FileIcon(path: path, size: AleraTokens.space16),
          Expanded(
            child: Tooltip(
              message: path,
              child: Text(
                [path, ?detail].join('  '),
                maxLines: 1,
                overflow: .ellipsis,
                style: AleraTokens.monoStyle,
              ),
            ),
          ),
          ConstrainedBox(
            constraints: BoxConstraints(maxWidth: box.maxWidth * _actionsShare),
            child: SingleChildScrollView(
              scrollDirection: .horizontal,
              reverse: true,
              child: Row(children: actions),
            ),
          ),
        ],
      ),
    ),
  );
}

/// A refresh keeps the previous content on screen until it is done.
Widget documentContent<T>(
  AsyncValue<T> value,
  Widget Function(T value) build,
) => switch (value) {
  AsyncValue(isLoading: false, error: final error?) => Builder(
    builder: (context) =>
        AleraEmptyState(message: context.tr(errorText(error))),
  ),
  AsyncValue(value: final value?) => build(value),
  _ => const Center(child: ManagementSpinner.indeterminate()),
};

class const _FilePane({
  required final String runtimeId,
  required final String workspaceId,
  required final WorkbenchDocument document,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<_FilePane> createState() => _FilePaneState();
}

class _FilePaneState extends ConsumerState<_FilePane> {
  final _editor = DocumentEditorController();
  bool _formatted = false;
  bool _blame = false;
  bool _navigating = false;

  String get _path => widget.document.path;

  DocumentKey get _key => (
    runtimeId: widget.runtimeId,
    workspaceId: widget.workspaceId,
    path: _path,
  );

  @override
  void didUpdateWidget(_FilePane old) {
    super.didUpdateWidget(old);
    final line = widget.document.line;
    if (line == null || identical(widget.document, old.document)) return;
    // Opened again to show this line.
    _formatted = false;
    _blame = false;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _editor.goTo(line);
    });
  }

  @override
  void dispose() {
    _editor.dispose();
    super.dispose();
  }

  Future<void> _discard(DocumentDraft draft) async {
    if (await confirmDiscard(context, _path, draft) && mounted) {
      ref.read(documentDraftsProvider.notifier).discard(_key);
    }
  }

  /// Goes to what the symbol at the cursor leads to, or lets the user choose
  /// when there is more than one place.
  Future<void> _navigate(
    DocumentDraft draft,
    MobileLanguageNavigationKind kind,
  ) async {
    final caret = _editor.caret;
    if (caret == null || _navigating) return;
    setState(() => _navigating = true);
    try {
      final client = await ref.read(
        hostConnectionProvider(widget.runtimeId).future,
      );
      final places = await navigateFrom(
        client,
        _key,
        draft,
        caret: caret,
        kind: kind,
      );
      if (!mounted) return;
      if (places.isEmpty) {
        throw StateError('Nothing was found for this symbol.');
      }
      void open(MobileLanguageLocation place) =>
          widget.onOpen(.new(path: place.relativePath, line: place.line + 1));
      if (places.length == 1) return open(places.single);
      await showDialog<void>(
        context: context,
        builder: (_) => CommandPalette(
          hint: 'Search these places',
          entries: [
            for (final place in places)
              .new(
                title:
                    '${place.relativePath.split('/').last}:${place.line + 1}',
                detail: place.relativePath,
                icon: LucideIcons.cornerDownRight,
                onSelected: () => open(place),
              ),
          ],
        ),
      );
    } on Object catch (error) {
      if (mounted) showError(context, error);
    } finally {
      if (mounted) setState(() => _navigating = false);
    }
  }

  /// Unsaved edits, or the file as it is on the Host. A draft without edits
  /// only counts until the version it was saved as has been read.
  DocumentDraft? _draft(AsyncValue<MobileWorkspaceTextPreview> preview) {
    final kept = ref.watch(
      documentDraftsProvider.select((drafts) => drafts[_key]),
    );
    if (kept != null && (kept.modified || preview.isLoading)) return kept;
    final client = ref.watch(hostConnectionProvider(widget.runtimeId)).value;
    return switch (preview.value) {
      final value?
          when value.isText && (client?.supportsWorkspaceTextEdit ?? false) =>
        DocumentDraft.of(value),
      _ => null,
    };
  }

  @override
  Widget build(BuildContext context) {
    final provider = workspaceFileTextProvider(
      widget.runtimeId,
      widget.workspaceId,
      _path,
    );
    final preview = ref.watch(provider);
    final draft = _draft(preview);
    final modified = draft?.modified ?? false;
    final markdown = RegExp(
      r'\.(md|markdown|mdx)$',
      caseSensitive: false,
    ).hasMatch(_path);
    final text = draft?.text ?? preview.value?.text;
    final changed = ref
        .watch(workspaceGitStatusProvider(widget.runtimeId, widget.workspaceId))
        .value
        ?.items
        .where((item) => item.relativePath == _path)
        .firstOrNull;
    final blame = workspaceBlameProvider(
      widget.runtimeId,
      widget.workspaceId,
      _path,
    );
    final client = ref.watch(hostConnectionProvider(widget.runtimeId)).value;
    final language = mobileNavigationLanguage(_path);
    final ValueChanged<MobileLanguageNavigationKind>? navigate =
        draft != null &&
            language != null &&
            (ref
                    .watch(
                      navigableLanguagesProvider(
                        widget.runtimeId,
                        widget.workspaceId,
                      ),
                    )
                    .value
                    ?.contains(language) ??
                false)
        ? (kind) => unawaited(_navigate(draft, kind))
        : null;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        DocumentBar(
          path: _path,
          detail: modified ? context.tr('Unsaved') : null,
          actions: [
            if (draft != null && !_formatted && !_blame) ...[
              ValueListenableBuilder(
                valueListenable: _editor.undo,
                builder: (_, history, _) => Row(
                  children: [
                    _action(
                      'Undo',
                      LucideIcons.undo2,
                      history.canUndo ? _editor.undo.undo : null,
                    ),
                    _action(
                      'Redo',
                      LucideIcons.redo2,
                      history.canRedo ? _editor.undo.redo : null,
                    ),
                  ],
                ),
              ),
              _action('Find in File', LucideIcons.search, _editor.find),
              _action('Go to Line', LucideIcons.hash, _editor.askLine),
              if (navigate != null)
                Builder(
                  builder: (button) => _action(
                    'Go to Symbol',
                    LucideIcons.cornerDownRight,
                    _navigating
                        ? null
                        : () => unawaited(
                            showMenuBelow(button, [
                              for (final (kind, label) in const [
                                (
                                  MobileLanguageNavigationKind.definition,
                                  'Go to Definition',
                                ),
                                (
                                  MobileLanguageNavigationKind.references,
                                  'Find References',
                                ),
                                (
                                  MobileLanguageNavigationKind.implementation,
                                  'Go to Implementation',
                                ),
                              ])
                                .new(
                                  label: label,
                                  icon: LucideIcons.cornerDownRight,
                                  onSelected: () => navigate(kind),
                                ),
                            ]),
                          ),
                  ),
                ),
            ],
            if (changed != null)
              _action(
                'View Diff',
                LucideIcons.fileDiff,
                () => widget.onOpen(
                  .new(
                    path: _path,
                    area: changed.untracked
                        ? .untracked
                        : changed.unstaged
                        ? .unstaged
                        : .staged,
                  ),
                ),
              ),
            if (_blame ||
                preview.value?.isText == true &&
                    (client?.supportsWorkspaceGitBlame ?? false))
              _action(
                _blame ? 'Hide Blame' : 'Show Blame',
                LucideIcons.userSearch,
                () => setState(() {
                  _blame = !_blame;
                  _formatted = false;
                }),
                selected: _blame,
              ),
            if (markdown && text != null)
              _action(
                _formatted ? 'Close Preview' : 'Open Preview',
                _formatted ? LucideIcons.fileText : LucideIcons.bookOpen,
                () => setState(() {
                  _formatted = !_formatted;
                  _blame = false;
                }),
              ),
            if (draft != null) ...[
              _action(
                'Discard Edits',
                LucideIcons.rotateCcw,
                modified ? () => unawaited(_discard(draft)) : null,
              ),
              _action(
                'Save File',
                LucideIcons.save,
                modified
                    ? () => unawaited(saveDocument(context, ref, _key))
                    : null,
              ),
            ],
            _action(
              'Refresh File',
              LucideIcons.refreshCw,
              () => ref.invalidate(_blame ? blame : provider),
            ),
          ],
        ),
        Expanded(
          child: _blame
              ? documentContent(
                  ref.watch(blame),
                  (page) => BlameView(
                    runtimeId: widget.runtimeId,
                    blame: page,
                    onOpen: widget.onOpen,
                  ),
                )
              : _formatted && text != null
              ? SelectionArea(
                  child: SingleChildScrollView(
                    padding: const EdgeInsets.all(AleraTokens.space24),
                    child: ManagementMarkdown(source: text),
                  ),
                )
              : draft != null
              ? DocumentEditor(
                  document: _key,
                  draft: draft,
                  controller: _editor,
                  line: widget.document.line,
                  onNavigate: navigate,
                )
              : documentContent(preview, _readOnly),
        ),
      ],
    );
  }

  Widget _action(
    String tooltip,
    IconData icon,
    VoidCallback? onPressed, {
    bool selected = false,
  }) => IconAction(
    tooltip: tooltip,
    icon: icon,
    selected: selected,
    size: AleraWebTokens.iconButtonSize,
    onPressed: onPressed,
  );

  Widget _readOnly(MobileWorkspaceTextPreview preview) => isPdf(_path)
      ? PdfDocument(
          runtimeId: widget.runtimeId,
          workspaceId: widget.workspaceId,
          path: _path,
        )
      : !preview.isText && isPicture(_path)
      ? ImageDocument(
          runtimeId: widget.runtimeId,
          workspaceId: widget.workspaceId,
          path: _path,
        )
      : !preview.isText
      ? AleraEmptyState(
          message: context.tr(
            'Only text, pictures and PDF files can be shown here.',
          ),
        )
      : DocumentTextView(preview: preview, document: widget.document);
}

/// Whether the edits may be thrown away. Asks only when there are any.
Future<bool> confirmDiscard(
  BuildContext context,
  String path,
  DocumentDraft? draft,
) async =>
    draft == null ||
    !draft.modified ||
    await confirmAction(
      context,
      title: 'Discard Edits?',
      message: context.tr('Your unsaved edits to {path} will be lost.', {
        'path': path,
      }),
      action: 'Discard',
    );
