import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/domain/moved_path.dart';
import 'package:alera_web/src/features/workbench/domain/workspace_text_format.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'document_drafts.g.dart';

typedef DocumentKey = ({String runtimeId, String workspaceId, String path});

/// A file being edited: the text on the Host it started from, and the edits.
class const DocumentDraft({
  required final String original,
  required final String originalSha256,
  required final WorkspaceTextFormat format,
  required final String text,
}) {
  /// Null when the file cannot be edited without damaging it.
  static DocumentDraft? of(MobileWorkspaceTextPreview preview) {
    final sha256 = preview.originalSha256;
    if (sha256 == null) return null;
    final format = WorkspaceTextFormat.of(
      preview.text,
      totalBytes: preview.totalBytes,
    );
    if (format == null) return null;
    final text = WorkspaceTextFormat.normalize(preview.text);
    return DocumentDraft(
      original: text,
      originalSha256: sha256,
      format: format,
      text: text,
    );
  }

  /// A file that was just created.
  factory empty(String sha256) => DocumentDraft(
    original: '',
    originalSha256: sha256,
    format: WorkspaceTextFormat.of('', totalBytes: 0)!,
    text: '',
  );

  bool get modified => text != original;

  DocumentDraft withText(String text) => DocumentDraft(
    original: original,
    originalSha256: originalSha256,
    format: format,
    text: text,
  );
}

enum SaveOutcome { saved, changedOnHost }

/// Unsaved edits. They outlive the editor, so that looking at a terminal or at
/// another workspace does not lose them.
@Riverpod(keepAlive: true)
class DocumentDrafts extends _$DocumentDrafts {
  @override
  Map<DocumentKey, DocumentDraft> build() {
    ref.listen(webAccountControllerProvider, (_, session) {
      if (session == null) state = const {};
    });
    return const {};
  }

  bool get hasUnsaved => state.values.any((draft) => draft.modified);

  void put(DocumentKey key, DocumentDraft draft) =>
      state = {...state, key: draft};

  void edit(DocumentKey key, String text) {
    final draft = state[key];
    if (draft != null && draft.text != text) put(key, draft.withText(text));
  }

  void discard(DocumentKey key) => state = {...state}..remove(key);

  /// Keeps the edits of a file with it when it, or a folder above it, is
  /// renamed. Drops them when it is deleted, which is a null [to].
  void follow(DocumentKey from, String? to) => state = {
    for (final MapEntry(:key, :value) in state.entries)
      if (key.runtimeId != from.runtimeId ||
          key.workspaceId != from.workspaceId ||
          !isPathAtOrIn(key.path, from.path))
        key: value
      else if (to != null)
        (
          runtimeId: key.runtimeId,
          workspaceId: key.workspaceId,
          path: movedPath(key.path, from.path, to)!,
        ): value,
  };

  /// Refuses to replace a version this draft did not start from, unless
  /// [overwrite] is set.
  Future<SaveOutcome> save(DocumentKey key, {bool overwrite = false}) async {
    final draft = state[key];
    if (draft == null) return .saved;
    final client = await ref.read(hostConnectionProvider(key.runtimeId).future);
    var base = draft.originalSha256;
    if (overwrite) base = await _hostSha256(client, key) ?? base;
    final String sha256;
    try {
      final result = await client.saveWorkspaceText(
        workspaceId: key.workspaceId,
        relativePath: key.path,
        expectedSha256: base,
        text: draft.format.encode(draft.text),
      );
      sha256 = result.sha256;
    } on Object {
      final current = await _hostSha256(client, key);
      if (current != null && current != base) return .changedOnHost;
      rethrow;
    }
    // Typing may have continued while the file was being saved.
    final latest = state[key];
    if (latest != null) {
      put(
        key,
        DocumentDraft(
          original: draft.text,
          originalSha256: sha256,
          format: draft.format,
          text: latest.text,
        ),
      );
    }
    ref.invalidate(
      workspaceFileTextProvider(key.runtimeId, key.workspaceId, key.path),
    );
    return .saved;
  }

  Future<String?> _hostSha256(
    MobileRuntimeClient client,
    DocumentKey key,
  ) async {
    final preview = await loadWorkspaceTextPreview(
      (offset, length) => client.readWorkspaceFile(
        workspaceId: key.workspaceId,
        relativePath: key.path,
        offset: offset,
        length: length,
      ),
    );
    return preview.originalSha256;
  }
}
