import 'dart:math' as math;

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_lines.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_rows.dart';

class MobileGitPatchLayout {
  const MobileGitPatchLayout(this.rows, this.maxChars);
  final List<MobileGitPatchRow> rows;
  final int maxChars;
}

/// Derived immutable layout attached weakly to the exact verified snapshot.
/// No global path-to-content cache: replacing/evicting the snapshot releases
/// its layout, and unrelated snapshots cannot reuse it by path alone.
class MobileGitPatchLayouts {
  MobileGitPatchLayouts._(String patch)
    : lines = List.unmodifiable(classifyMobileGitPatchLines(patch));

  static const previewLimit = 2048;
  static const _maxLines = 4096;
  static const _maxCachedRows = 8192;
  static const _maxPatchUnits = 256 * 1024;
  static final _snapshots = Expando<MobileGitPatchLayouts>('Git patch layouts');

  final List<MobileGitPatchLine> lines;
  final _variants = <(MobileGitPatchMode, bool), MobileGitPatchLayout>{};

  static MobileGitPatchLayouts forPatch(
    String patch, {
    MobileWorkspaceFileDiff? snapshot,
  }) {
    final key =
        snapshot != null &&
            snapshot.patch == patch &&
            patch.length <= _maxPatchUnits
        ? snapshot
        : null;
    if (key != null) {
      final saved = _snapshots[key];
      if (saved != null) return saved;
    }
    final result = MobileGitPatchLayouts._(patch);
    if (key != null && result.lines.length <= _maxLines) {
      _snapshots[key] = result;
    }
    return result;
  }

  MobileGitPatchLayout layout({
    required MobileGitPatchMode mode,
    required bool changesOnly,
  }) {
    final key = (mode, changesOnly);
    final cached = _variants.remove(key);
    if (cached != null) {
      _variants[key] = cached;
      return cached;
    }
    final rows = buildMobileGitPatchRows(
      lines,
      mode: mode,
      changesOnly: changesOnly,
    );
    var maxChars = 0;
    for (final row in rows) {
      for (final line in [row.left, row.right]) {
        if (line == null) continue;
        maxChars = math.max(maxChars, math.min(line.text.length, previewLimit));
      }
    }
    final result = MobileGitPatchLayout(rows, maxChars);
    if (rows.length <= _maxCachedRows) {
      _variants[key] = result;
      while (_variants.values.fold<int>(
            0,
            (sum, entry) => sum + entry.rows.length,
          ) >
          _maxCachedRows) {
        _variants.remove(_variants.keys.first);
      }
    }
    return result;
  }
}
