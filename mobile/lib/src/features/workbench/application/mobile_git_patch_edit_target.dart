import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_syntax.dart';

/// Exact new-side source coordinate, not an editable patch row.
typedef MobileGitPatchEditTarget = ({int line, String evidence});

/// Resolve a displayed Git line against a freshly downloaded complete file.
/// Git coordinates are 1-based, while the shared editor uses UTF-16 offsets.
/// A changed/missing source line must never be guessed.
int? mobileGitPatchEditOffset(String text, MobileGitPatchEditTarget target) {
  final index = MobileWorkspaceLineIndex(text);
  if (target.line < 1 || target.line > index.starts.length) return null;
  final start = index.starts[target.line - 1];
  // The editor's virtual final line is not a Git source line.
  if (start == text.length) return null;
  var end = target.line < index.starts.length
      ? index.starts[target.line]
      : text.length;
  if (end > start && text.codeUnitAt(end - 1) == 10) {
    end--;
    if (end > start && text.codeUnitAt(end - 1) == 13) end--;
  }
  if (text.substring(start, end) != target.evidence) return null;
  return start;
}
