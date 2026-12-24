import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_bot_worktree.dart';
import 'package:alera/src/features/management_agent/application/management_path_text.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/infra/terminal_clipboard.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:path/path.dart' as p;

/// Files, or a picture, on the clipboard. Copied text wins over the picture
/// that office apps put beside it.
Future<List<ManagementAttachment>> managementPastedFiles(
  TerminalClipboard clipboard,
) async {
  final files = await clipboard.readFilePaths();
  if (files.isNotEmpty) return files.map(ManagementAttachment.file).toList();
  if ((await clipboard.readText())?.isNotEmpty ?? false) return const [];
  final picture = await clipboard.saveImageAsTempFile();
  return [if (picture != null) ManagementAttachment.file(picture)];
}

/// Finds files of the worktree a Bot chat works in. The Agent of a chat runs
/// in a folder of its Bot, so whole paths are inserted.
Future<List<ManagementSuggestion>?> findManagementChatFiles({
  required ManagementAgentClient client,
  required WorkbenchState workbench,
  required WorkspaceFileService files,
  required List<String> excludedDirectories,
  required String sessionId,
  required String query,
}) async {
  final target = (await client.bots()).bots
      .map((bot) => bot.worktreesBySession[sessionId])
      .nonNulls
      .firstOrNull;
  // Only folders of this computer can be searched and read here.
  if (target == null || target.hostId != 'local') return null;
  final choice = resolveManagementBotWorktree(
    managementBotWorktreeChoices(workbench),
    target,
  );
  if (choice == null) return null;
  final root = choice.workspace.path;
  final found = await files.searchQuickOpenCached(
    workspacePath: root,
    excludedDirectories: excludedDirectories,
    query: query,
    includeGitignored: false,
    limit: 20,
  );
  return [
    for (final match in found)
      (
        insert: managementPathText(
          p.normalize(p.joinAll([root, ...match.relativePath.split('/')])),
        ),
        title: p.posix.basename(match.relativePath),
        detail: p.posix.dirname(match.relativePath) == '.'
            ? ''
            : p.posix.dirname(match.relativePath),
      ),
  ];
}
