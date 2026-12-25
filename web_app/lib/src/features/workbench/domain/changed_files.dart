import 'package:alera_mobile/remote_client.dart';

/// One row per comparison a file has: a file with both staged and unstaged
/// changes appears twice. Hosts also flag an untracked file as unstaged, which
/// would show the same new file again.
List<(MobileWorkspaceGitStatusEntry, MobileGitDiffArea)> changedFiles(
  List<MobileWorkspaceGitStatusEntry> items,
) => [
  for (final item in items) ...[
    if (item.untracked)
      (item, .untracked)
    else if (item.unstaged || !item.staged)
      (item, .unstaged),
    if (item.staged) (item, .staged),
  ],
];
