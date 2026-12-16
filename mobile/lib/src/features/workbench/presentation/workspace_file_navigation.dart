import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_directory_browser_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_viewer_screen.dart';
import 'package:flutter/material.dart';

/// One file-navigation path for the workspace menu and the terminal toolbar.
/// A legacy Host retains its existing Quick Open fallback.
Future<void> openMobileWorkspaceFiles(
  BuildContext context, {
  required MobileCodexWorkspaceClient client,
  required String hostId,
  required WorkspaceSummary workspace,
}) async {
  if (!client.supportsCodexWorkspaceFiles || !context.mounted) return;
  if (client.supportsWorkspaceDirectoryBrowse) {
    await Navigator.of(context).push<void>(
      MaterialPageRoute<void>(
        builder: (_) => WorkspaceDirectoryBrowserScreen(
          hostId: hostId,
          workspaceId: workspace.id,
          workspaceName: workspace.name,
        ),
      ),
    );
    return;
  }
  final path = await showWorkspaceFilePickerSheet(
    context,
    watchClient: client,
    workspaceId: workspace.id,
    start: () => client.startWorkspaceQuickOpen(workspace.id),
    search: (session, query) =>
        client.searchWorkspaceQuickOpen(session, query, limit: 150),
    stop: client.stopWorkspaceQuickOpen,
  );
  if (path == null || !context.mounted) return;
  await Navigator.of(context).push<void>(
    MaterialPageRoute<void>(
      builder: (_) => WorkspaceFileViewerScreen(
        hostId: hostId,
        workspaceId: workspace.id,
        relativePath: path,
      ),
    ),
  );
}
