import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/document_editor.dart';
import 'package:alera_web/src/features/workbench/presentation/document_text_view.dart';
import 'package:alera_web/src/features/workbench/presentation/image_document.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Text or changes of one workspace file. Text can be edited.
class const DocumentPane({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final WorkbenchDocument document,
}) extends ConsumerWidget {
  // Fixed, so that starting to edit does not move the text.
  static const _toolbarHeight = 40.0;

  DocumentKey get _key =>
      (runtimeId: runtimeId, workspaceId: workspaceId, path: document.path);

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final isFile = document.isFile;
    final changes = workspaceFileChangesProvider(
      runtimeId,
      workspaceId,
      document,
    );
    final text = workspaceFileTextProvider(
      runtimeId,
      workspaceId,
      document.path,
    );
    final draft = isFile
        ? ref.watch(documentDraftsProvider.select((drafts) => drafts[_key]))
        : null;
    final preview = isFile && draft == null ? ref.watch(text) : null;
    final editable = switch (preview) {
      AsyncValue(value: final value?) => DocumentDraft.of(value),
      _ => null,
    };
    final client = ref.watch(hostConnectionProvider(runtimeId)).value;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Container(
          height: _toolbarHeight,
          padding: const EdgeInsets.only(left: AleraTokens.space12),
          child: Row(
            children: [
              Expanded(
                child: Text(switch (document) {
                  WorkbenchDocument(:final area?) =>
                    '${document.path} (${area.label})',
                  WorkbenchDocument(:final commit?) =>
                    '${document.path} (${commit.substring(0, 7)})',
                  _ => document.path,
                }, overflow: .ellipsis),
              ),
              if (draft != null) ...[
                TextButton(
                  onPressed: () => _stopEditing(context, ref, draft),
                  child: Text(draft.modified ? 'Discard Edits' : 'Done'),
                ),
                TextButton(
                  onPressed: draft.modified
                      ? () => saveDocument(context, ref, _key)
                      : null,
                  child: const Text('Save'),
                ),
              ] else ...[
                if (editable != null &&
                    (client?.supportsWorkspaceTextEdit ?? false))
                  IconButton(
                    tooltip: 'Edit File',
                    onPressed: () => ref
                        .read(documentDraftsProvider.notifier)
                        .put(_key, editable),
                    icon: const Icon(
                      LucideIcons.pencil,
                      size: AleraTokens.space16,
                    ),
                  ),
                IconButton(
                  tooltip: 'Refresh File',
                  onPressed: () =>
                      isFile ? ref.invalidate(text) : ref.invalidate(changes),
                  icon: const Icon(
                    LucideIcons.refreshCw,
                    size: AleraTokens.space16,
                  ),
                ),
              ],
            ],
          ),
        ),
        const Divider(height: 1),
        Expanded(
          child: draft != null
              ? DocumentEditor(
                  key: document.line == null ? null : ObjectKey(document),
                  document: _key,
                  draft: draft,
                  line: document.line,
                )
              : preview != null
              ? _content(preview, _text)
              : _content(
                  ref.watch(changes),
                  (diff) => MobileGitPatchView(
                    patch: diff.patch,
                    truncated: diff.truncated,
                  ),
                ),
        ),
      ],
    );
  }

  Future<void> _stopEditing(
    BuildContext context,
    WidgetRef ref,
    DocumentDraft draft,
  ) async {
    if (await confirmDiscard(context, document.path, draft)) {
      ref.read(documentDraftsProvider.notifier).discard(_key);
    }
  }

  // A refresh keeps the previous content on screen until it is done.
  Widget _content<T>(AsyncValue<T> value, Widget Function(T value) build) =>
      switch (value) {
        AsyncValue(isLoading: false, error: final error?) => AleraEmptyState(
          message: '$error',
        ),
        AsyncValue(value: final value?) => build(value),
        _ => const Center(child: CircularProgressIndicator()),
      };

  Widget _text(MobileWorkspaceTextPreview preview) =>
      !preview.isText && isPicture(document.path)
      ? ImageDocument(
          runtimeId: runtimeId,
          workspaceId: workspaceId,
          path: document.path,
        )
      : !preview.isText
      ? const AleraEmptyState(
          message: 'Only text and pictures can be shown here.',
        )
      : DocumentTextView(preview: preview, document: document);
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
      message: 'Your unsaved edits to $path will be lost.',
      action: 'Discard',
    );
