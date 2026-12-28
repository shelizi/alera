import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:flutter/widgets.dart';

const String _unsavedFiles =
    'Worktree has uncommitted or untracked files ({count}). '
    'Commit or discard them, then remove it again.';
final RegExp _unsavedFilesPattern = RegExp(
  RegExp.escape(_unsavedFiles).replaceFirst(r'\{count\}', r'(\d+)'),
);

/// The runtime explains in English why it did not remove a worktree. Anything
/// but the reasons known here is shown as it came.
String workspaceRemovalErrorText(BuildContext context, Object error) {
  const locked = 'Worktree is locked by Git';
  return error
      .toString()
      .replaceAllMapped(
        _unsavedFilesPattern,
        (match) =>
            mobileText(context, _unsavedFiles, {'count': match.group(1)}),
      )
      .replaceAll(locked, mobileText(context, locked));
}
