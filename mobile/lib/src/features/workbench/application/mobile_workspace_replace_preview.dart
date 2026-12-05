import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart'
    show MobileRuntimeConflictException;
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_syntax.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_search.dart';
import 'package:crypto/crypto.dart' as crypto;

const maxMobileReplacePreviewFiles = 32;
const maxMobileReplacePreviewMatches = 4000;
const maxMobileReplaceLiteralBytes = 512;

bool validMobileReplaceLiteral(String text) =>
    text.length <= maxMobileReplaceLiteralBytes &&
    !text.codeUnits.any(
      (unit) => (unit < 32 && unit != 9) || (unit >= 127 && unit <= 159),
    ) &&
    utf8.encode(text).length <= maxMobileReplaceLiteralBytes &&
    utf8.decode([0x61, ...utf8.encode(text)]).substring(1) == text;

/// Expand Host capture ranges; never rerun the search with a different engine.
/// Unknown references are rejected rather than silently dropping text.
String expandMobileWorkspaceRegexReplacement(
  String template,
  MobileWorkspaceContentHit hit,
) {
  final captures = hit.captures;
  if (captures == null) {
    throw const FormatException(
      'Host capture data unavailable. Update the Host or use literal replacement.',
    );
  }
  final output = StringBuffer();
  var i = 0;
  while (i < template.length) {
    final start = i;
    while (i < template.length && template.codeUnitAt(i) != 36) {
      i++;
    }
    output.write(template.substring(start, i));
    if (i == template.length) break;
    i++;
    if (i < template.length && template.codeUnitAt(i) == 36) {
      output.write(r'$');
      i++;
      continue;
    }
    String reference;
    if (i < template.length && template.codeUnitAt(i) == 123) {
      final end = template.indexOf('}', i + 1);
      if (end < 0) {
        throw const FormatException('Unclosed capture reference.');
      }
      reference = template.substring(i + 1, end);
      i = end + 1;
    } else {
      final refStart = i;
      while (i < template.length) {
        final ch = template.codeUnitAt(i);
        if (!((ch >= 48 && ch <= 57) ||
            (ch >= 65 && ch <= 90) ||
            (ch >= 97 && ch <= 122) ||
            ch == 95)) {
          break;
        }
        i++;
      }
      if (i == refStart) {
        output.write(r'$');
        continue;
      }
      reference = template.substring(refStart, i);
    }
    final index = RegExp(r'^[0-9]+$').hasMatch(reference)
        ? int.tryParse(reference)
        : captures.names[reference];
    if (index == null || index < 0 || index >= captures.ranges.length) {
      throw FormatException('Unknown capture reference: $reference');
    }
    final range = captures.ranges[index];
    if (range != null) {
      output.write(hit.matched.substring(range.$1, range.$2));
    }
  }
  return output.toString();
}

class MobileWorkspaceReplaceChange {
  const MobileWorkspaceReplaceChange({
    required this.hit,
    required this.excerpt,
    required this.replacement,
    required this.start,
    required this.end,
  });

  final MobileWorkspaceContentHit hit;
  final MobileWorkspaceTextExcerpt excerpt;
  final String replacement;
  final int start;
  final int end;

  bool get changed => excerpt.matched != replacement;
}

/// Immutable plan for one exact snapshot. Keep the original raw-byte hash
/// separate from the search's decoded-text hash; preserve a UTF-8 BOM.
class MobileWorkspaceReplaceFilePlan {
  const MobileWorkspaceReplaceFilePlan({
    required this.relativePath,
    required this.expectedSha256,
    required this.textSha256,
    required this.newText,
    required this.originalBytes,
    required this.newBytes,
    required this.changes,
  });

  final String relativePath;
  final String expectedSha256;
  final String textSha256;
  final String newText;
  final int originalBytes;
  final int newBytes;
  final List<MobileWorkspaceReplaceChange> changes;

  int get changedCount => changes.where((change) => change.changed).length;
}

class MobileWorkspaceReplaceFileIssue {
  const MobileWorkspaceReplaceFileIssue(this.relativePath, this.message);

  final String relativePath;
  final String message;
}

class MobileWorkspaceReplacePreview {
  const MobileWorkspaceReplacePreview({
    required this.files,
    required this.issues,
    required this.selectedMatches,
  });

  final List<MobileWorkspaceReplaceFilePlan> files;
  final List<MobileWorkspaceReplaceFileIssue> issues;
  final int selectedMatches;
  bool get complete => issues.isEmpty;
  int get changedCount =>
      files.fold(0, (count, file) => count + file.changedCount);
}

String _sha(List<int> bytes) => crypto.sha256.convert(bytes).toString();

bool _scalarBoundary(String text, int offset) =>
    offset == 0 ||
    offset == text.length ||
    !(text.codeUnitAt(offset) >= 0xdc00 &&
        text.codeUnitAt(offset) <= 0xdfff &&
        text.codeUnitAt(offset - 1) >= 0xd800 &&
        text.codeUnitAt(offset - 1) <= 0xdbff);

/// Verify every selected match against one complete, valid UTF-8 snapshot.
/// No query rerun, snippet substitution, overlapping ranges or partial writes.
MobileWorkspaceReplaceFilePlan planMobileWorkspaceReplacement(
  MobileWorkspaceTextPreview preview,
  List<MobileWorkspaceContentHit> hits,
  String replacement, {
  bool expandCaptures = false,
}) {
  if (hits.isEmpty ||
      hits.length > maxMobileReplacePreviewMatches ||
      !validMobileReplaceLiteral(replacement)) {
    throw const FormatException('Invalid replacement selection or literal.');
  }
  if (!preview.isText ||
      preview.truncated ||
      preview.originalSha256 == null ||
      preview.totalBytes < 0 ||
      preview.text.length > maxMobileWorkspaceTextEditBytes ||
      preview.totalBytes > maxMobileWorkspaceTextEditBytes) {
    throw const FormatException(
      'File is not a complete editable UTF-8 snapshot (256 KiB limit).',
    );
  }
  final text = preview.text;
  final bytes = utf8.encode(text);
  if (bytes.length > maxMobileWorkspaceTextEditBytes) {
    throw const FormatException('File exceeds the 256 KiB edit limit.');
  }
  final textSha = _sha(bytes);
  // utf8.decode removes one leading BOM. Detect it using the original byte
  // length and hash so the replacement draft preserves the actual encoding.
  final hadBom =
      preview.totalBytes == bytes.length + 3 &&
      _sha([0xef, 0xbb, 0xbf, ...bytes]) == preview.originalSha256;
  if (text.contains('\u0000') ||
      utf8.decode([0x61, ...bytes]).substring(1) != text ||
      (!hadBom &&
          (preview.totalBytes != bytes.length ||
              textSha != preview.originalSha256))) {
    throw const FormatException(
      'File bytes do not match the verified snapshot.',
    );
  }
  final index = MobileWorkspaceLineIndex(text);
  final changes = <MobileWorkspaceReplaceChange>[];
  var outputBytes = preview.totalBytes;
  var totalReplacementBytes = 0;
  for (final hit in hits) {
    if (hit.relativePath != preview.relativePath ||
        hit.textSha256 != textSha ||
        hit.line < 1 ||
        hit.line > index.starts.length ||
        hit.column < 1 ||
        hit.matched.isEmpty ||
        hit.matched.length > 512) {
      throw const FormatException('Search snapshot changed. Search again.');
    }
    final lineStart = index.starts[hit.line - 1];
    var lineEnd = hit.line < index.starts.length
        ? index.starts[hit.line] - 1
        : text.length;
    if (lineEnd > lineStart && text.codeUnitAt(lineEnd - 1) == 13) {
      lineEnd--;
    }
    final start = lineStart + hit.column - 1;
    final end = start + hit.matched.length;
    if (start > lineEnd ||
        end > lineEnd ||
        !_scalarBoundary(text, start) ||
        !_scalarBoundary(text, end) ||
        text.substring(start, end) != hit.matched) {
      throw const FormatException(
        'Search match no longer agrees with the file.',
      );
    }
    final expanded = expandCaptures
        ? expandMobileWorkspaceRegexReplacement(replacement, hit)
        : replacement;
    final replacementBytes = utf8.encode(expanded).length;
    totalReplacementBytes += replacementBytes;
    if (totalReplacementBytes > maxMobileWorkspaceTextEditBytes) {
      throw const FormatException(
        'Replacement would exceed the 256 KiB edit limit.',
      );
    }
    final excerpt = mobileWorkspaceTextExcerpt(
      text,
      MobileWorkspaceTextHit(
        start: start,
        end: end,
        lineStart: lineStart,
        lineEnd: lineEnd,
        lineNumber: hit.line,
      ),
      contextLength: 32,
    );
    changes.add(
      MobileWorkspaceReplaceChange(
        hit: hit,
        excerpt: excerpt,
        replacement: expanded,
        start: start,
        end: end,
      ),
    );
    outputBytes += replacementBytes - utf8.encode(hit.matched).length;
  }
  changes.sort((a, b) => a.start.compareTo(b.start));
  var offset = 0;
  for (final change in changes) {
    if (change.start < offset) {
      throw const FormatException('Duplicate or overlapping search matches.');
    }
    offset = change.end;
  }
  if (outputBytes > maxMobileWorkspaceTextEditBytes) {
    throw const FormatException(
      'Replacement would exceed the 256 KiB edit limit.',
    );
  }
  final output = StringBuffer();
  if (hadBom) output.write('\ufeff');
  offset = 0;
  for (final change in changes) {
    output.write(text.substring(offset, change.start));
    output.write(change.replacement);
    offset = change.end;
  }
  output.write(text.substring(offset));
  final newText = output.toString();
  if (utf8.encode(newText).length != outputBytes) {
    throw const FormatException('Replacement byte budget disagrees.');
  }
  return MobileWorkspaceReplaceFilePlan(
    relativePath: preview.relativePath,
    expectedSha256: preview.originalSha256!,
    textSha256: textSha,
    newText: newText,
    originalBytes: preview.totalBytes,
    newBytes: outputBytes,
    changes: List.unmodifiable(changes),
  );
}

/// Sequential, bounded read-only preparation. Each distinct file is loaded
/// once. Stop checking additional files if the screen is closed; no writes.
Future<MobileWorkspaceReplacePreview?> prepareMobileWorkspaceReplacePreview({
  required List<MobileWorkspaceContentHit> hits,
  required String replacement,
  bool expandCaptures = false,
  required Future<MobileWorkspaceTextPreview> Function(String path) read,
  required bool Function() isCurrent,
  void Function(int completed, int total)? progress,
}) async {
  if (hits.isEmpty ||
      hits.length > maxMobileReplacePreviewMatches ||
      !validMobileReplaceLiteral(replacement)) {
    throw const FormatException('Invalid replacement selection or literal.');
  }
  final grouped = <String, List<MobileWorkspaceContentHit>>{};
  for (final hit in hits) {
    grouped.putIfAbsent(hit.relativePath, () => []).add(hit);
  }
  if (grouped.length > maxMobileReplacePreviewFiles) {
    throw const FormatException('Select at most 32 files per preview.');
  }
  final files = <MobileWorkspaceReplaceFilePlan>[];
  final issues = <MobileWorkspaceReplaceFileIssue>[];
  var completed = 0;
  for (final entry in grouped.entries) {
    if (!isCurrent()) return null;
    try {
      final preview = await read(entry.key);
      if (!isCurrent()) return null;
      files.add(
        planMobileWorkspaceReplacement(
          preview,
          entry.value,
          replacement,
          expandCaptures: expandCaptures,
        ),
      );
    } on FormatException catch (error) {
      issues.add(MobileWorkspaceReplaceFileIssue(entry.key, error.message));
    } on Object {
      issues.add(
        MobileWorkspaceReplaceFileIssue(
          entry.key,
          'Could not read the current file.',
        ),
      );
    }
    if (!isCurrent()) return null;
    progress?.call(++completed, grouped.length);
  }
  return MobileWorkspaceReplacePreview(
    files: List.unmodifiable(files),
    issues: List.unmodifiable(issues),
    selectedMatches: hits.length,
  );
}

typedef MobileReplaceFileWriter =
    Future<MobileWorkspaceTextSaveResult> Function(
      MobileWorkspaceReplaceFilePlan file,
    );

enum MobileReplaceWriteStatus { saved, conflict, unconfirmed, notAttempted }

class MobileReplaceWriteOutcome {
  const MobileReplaceWriteOutcome(this.file, this.status);

  final MobileWorkspaceReplaceFilePlan file;
  final MobileReplaceWriteStatus status;
}

/// Apply only the reviewed plans. The Host must compare expectedSha256 with
/// the current raw bytes in its guarded write operation, not in a separate
/// client read. Never retry a write whose acknowledgement may have been lost.
Future<List<MobileReplaceWriteOutcome>> applyMobileWorkspaceReplacement({
  required MobileWorkspaceReplacePreview preview,
  required MobileReplaceFileWriter write,
  required bool Function() shouldContinue,
  void Function(MobileReplaceWriteOutcome outcome)? progress,
}) async {
  final files = preview.files.where((file) => file.changedCount > 0).toList();
  if (files.length > maxMobileReplacePreviewFiles ||
      files.map((file) => file.relativePath).toSet().length != files.length ||
      files.fold(0, (int sum, file) => sum + file.changes.length) >
          maxMobileReplacePreviewMatches ||
      files.any(
        (file) =>
            !RegExp(r'^[a-f0-9]{64}$').hasMatch(file.expectedSha256) ||
            file.newText.contains('\u0000') ||
            file.newBytes > maxMobileWorkspaceTextEditBytes ||
            utf8.encode(file.newText).length != file.newBytes,
      )) {
    throw const FormatException('Invalid replacement plan. Preview again.');
  }
  final outcomes = <MobileReplaceWriteOutcome>[];
  var uncertain = false;
  for (final file in files) {
    MobileReplaceWriteStatus status;
    if (uncertain || !shouldContinue()) {
      status = MobileReplaceWriteStatus.notAttempted;
    } else {
      try {
        final result = await write(file);
        if (result.relativePath != file.relativePath ||
            result.sha256 != _sha(utf8.encode(file.newText)) ||
            result.sizeBytes != file.newBytes) {
          throw const FormatException(
            'Write acknowledgement does not match the reviewed bytes.',
          );
        }
        status = MobileReplaceWriteStatus.saved;
      } on MobileRuntimeConflictException {
        status = MobileReplaceWriteStatus.conflict;
      } on Object {
        // The server may have committed before a connection/response failure.
        // Stop dispatching and require a fresh search instead of retrying.
        uncertain = true;
        status = MobileReplaceWriteStatus.unconfirmed;
      }
    }
    final outcome = MobileReplaceWriteOutcome(file, status);
    outcomes.add(outcome);
    progress?.call(outcome);
  }
  return List.unmodifiable(outcomes);
}
