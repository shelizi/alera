import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_lines.dart';

enum MobileGitPatchMode { unified, split }

class const MobileGitPatchRow({
  required final MobileGitPatchLine? left,
  final MobileGitPatchLine? right,
  final bool spanning = false,
});

/// Build only from the received patch, never invent source outside its hunks.
List<MobileGitPatchRow> buildMobileGitPatchRows(
  List<MobileGitPatchLine> lines, {
  required MobileGitPatchMode mode,
  required bool changesOnly,
}) {
  final rows = <MobileGitPatchRow>[];
  for (var index = 0; index < lines.length;) {
    final line = lines[index];
    final kind = line.kind;
    final context =
        kind == .context &&
        (line.oldLineNumber != null || line.newLineNumber != null);
    if (changesOnly && context) {
      index++;
      continue;
    }
    if (mode == .unified) {
      rows.add(MobileGitPatchRow(left: line, spanning: true));
      index++;
      continue;
    }
    if (kind == .removed || kind == .added) {
      final removed = <MobileGitPatchLine>[];
      final added = <MobileGitPatchLine>[];
      while (index < lines.length && lines[index].kind == .removed) {
        removed.add(lines[index++]);
      }
      while (index < lines.length && lines[index].kind == .added) {
        added.add(lines[index++]);
      }
      final length = removed.length > added.length
          ? removed.length
          : added.length;
      for (var i = 0; i < length; i++) {
        rows.add(
          MobileGitPatchRow(
            left: i < removed.length ? removed[i] : null,
            right: i < added.length ? added[i] : null,
          ),
        );
      }
    } else {
      rows.add(
        MobileGitPatchRow(
          left: line,
          right: context ? line : null,
          spanning: !context,
        ),
      );
      index++;
    }
  }
  return List.unmodifiable(rows);
}

class const MobileGitPatchHit({
  required final int row,
  required final int side,
  required final int start,
  required final int end,
});

class const MobileGitPatchSearch({
  required final List<MobileGitPatchHit> hits,
  required final bool capped,
});

/// Search original strings so offsets remain UTF-16-safe even for CJK,
/// case-insensitive matching and surrogate pairs. Shared context is counted once.
MobileGitPatchSearch searchMobileGitPatch(
  List<MobileGitPatchRow> rows,
  String query, {
  int maxHits = 10000,
}) {
  if (query.isEmpty || maxHits <= 0) {
    return const MobileGitPatchSearch(hits: [], capped: false);
  }
  final pattern = RegExp(
    RegExp.escape(query),
    caseSensitive: false,
    unicode: true,
  );
  final hits = <MobileGitPatchHit>[];
  for (var rowIndex = 0; rowIndex < rows.length; rowIndex++) {
    final row = rows[rowIndex];
    final lines = [row.left, if (!identical(row.left, row.right)) row.right];
    for (var side = 0; side < lines.length; side++) {
      final line = lines[side];
      if (line == null) continue;
      for (final match in pattern.allMatches(line.text)) {
        if (hits.length == maxHits) {
          return MobileGitPatchSearch(
            hits: List.unmodifiable(hits),
            capped: true,
          );
        }
        hits.add(
          MobileGitPatchHit(
            row: rowIndex,
            side: side,
            start: match.start,
            end: match.end,
          ),
        );
      }
    }
  }
  return MobileGitPatchSearch(hits: List.unmodifiable(hits), capped: false);
}
