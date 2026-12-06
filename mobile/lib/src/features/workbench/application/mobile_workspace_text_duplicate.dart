import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:crypto/crypto.dart' as crypto;

/// A copy is of a reviewed, complete UTF-8 snapshot, not a mutable reference
/// to a Host file. Dart's UTF-8 decoder strips the initial BOM; restore it
/// only when the original byte count and SHA-256 prove it was present.
String? exactWorkspaceDuplicateText(MobileWorkspaceTextPreview preview) {
  final hash = preview.originalSha256;
  if (!preview.isText ||
      preview.truncated ||
      hash == null ||
      preview.totalBytes < 0 ||
      preview.totalBytes > maxMobileWorkspaceTextEditBytes ||
      preview.text.contains('\u0000')) {
    return null;
  }
  bool matches(String text) {
    final bytes = utf8.encode(text);
    return bytes.length == preview.totalBytes &&
        crypto.sha256.convert(bytes).toString() == hash;
  }

  if (matches(preview.text)) return preview.text;
  final withBom = '\ufeff${preview.text}';
  return matches(withBom) ? withBom : null;
}

String suggestWorkspaceDuplicateName(String sourceName) {
  final dot = sourceName.lastIndexOf('.');
  final candidate = dot > 0
      ? '${sourceName.substring(0, dot)} copy${sourceName.substring(dot)}'
      : '$sourceName copy';
  return isSafeWorkspaceDuplicateName(candidate, sourceName)
      ? candidate
      : 'copy.txt';
}

bool isSafeWorkspaceDuplicateName(String name, String sourceName) =>
    isSafeMobileWorkspaceFileName(name) &&
    utf8.encode(name).length <= 255 &&
    name.toLowerCase() != sourceName.toLowerCase();

String workspaceDuplicatePath(String sourcePath, String name) {
  final slash = sourcePath.lastIndexOf('/');
  final original = sourcePath.substring(slash + 1);
  if (!isSafeWorkspaceDuplicateName(name, original)) {
    throw ArgumentError('Choose a different portable filename.');
  }
  return slash < 0 ? name : '${sourcePath.substring(0, slash + 1)}$name';
}

/// Use the existing no-clobber create RPC. The source is reread after the
/// user confirms, and the new file contains the reviewed bytes, even if the
/// original changes after that final read. There is deliberately no retry.
Future<MobileWorkspaceTextSaveResult> duplicateReviewedWorkspaceText({
  required MobileWorkspaceTextPreview observed,
  required String newName,
  required Future<MobileWorkspaceTextPreview> Function() reread,
  required Future<MobileWorkspaceTextSaveResult> Function(
    String path,
    String text,
  )
  create,
  required bool Function() scopeCurrent,
}) async {
  final text = exactWorkspaceDuplicateText(observed);
  if (text == null) {
    throw StateError('Duplicate requires complete verified UTF-8 text.');
  }
  final target = workspaceDuplicatePath(observed.relativePath, newName);
  if (!scopeCurrent()) throw StateError('Connection or file changed.');
  final fresh = await reread();
  if (!scopeCurrent() ||
      fresh.relativePath != observed.relativePath ||
      fresh.originalSha256 != observed.originalSha256 ||
      exactWorkspaceDuplicateText(fresh) != text) {
    throw StateError('Source changed. Reload and review the file first.');
  }
  final receipt = await create(target, text);
  if (!scopeCurrent() ||
      receipt.relativePath != target ||
      receipt.sha256 != observed.originalSha256 ||
      receipt.sizeBytes != observed.totalBytes) {
    throw StateError('Copy not confirmed. Refresh before retrying.');
  }
  return receipt;
}
