import 'package:alera_management/alera_management.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:flutter/material.dart';

/// The tab in which an Agent of the chat works.
typedef MobileWorkerPlace = ({
  WorkspaceSummary workspace,
  WorkspaceTabSummary tab,
});

/// Null when its tab or its worktree is gone.
Future<MobileWorkerPlace?> findMobileWorker(
  MobileRuntimeClient client,
  ManagementAssignment worker,
) async {
  final workspace = (await client.listWorkspaces())
      .where((item) => item.id == worker.workspaceId)
      .firstOrNull;
  if (workspace == null) return null;
  final tab = (await client.listTabs(workspace.id))
      .where((item) => item.id == worker.tabId && item.isTerminal)
      .firstOrNull;
  return tab == null ? null : (workspace: workspace, tab: tab);
}

Route<void> mobileWorkerRoute(String hostId, MobileWorkerPlace place) =>
    MaterialPageRoute<void>(
      builder: (_) => WorkspaceTabsScreen(
        hostId: hostId,
        workspace: place.workspace,
        initialTabId: place.tab.id,
        initialTerminalSessionId: place.tab.terminalSessionId,
      ),
    );
