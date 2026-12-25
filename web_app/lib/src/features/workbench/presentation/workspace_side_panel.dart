import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/file_tree_panel.dart';
import 'package:alera_web/src/features/workbench/presentation/git_changes_panel.dart';
import 'package:flutter/material.dart';

/// Changes and files of the selected workspace.
class const WorkspaceSidePanel({
  super.key,
  required final String runtimeId,
  required final WorkspaceSummary workspace,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => DefaultTabController(
    length: 2,
    child: Material(
      color: AleraTokens.surface,
      child: Column(
        children: [
          const TabBar(
            tabs: [
              Tab(text: 'Changes'),
              Tab(text: 'Files'),
            ],
          ),
          Expanded(
            child: TabBarView(
              children: [
                GitChangesPanel(
                  runtimeId: runtimeId,
                  workspace: workspace,
                  onOpen: onOpen,
                ),
                FileTreePanel(
                  runtimeId: runtimeId,
                  workspaceId: workspace.id,
                  onOpen: onOpen,
                ),
              ],
            ),
          ),
        ],
      ),
    ),
  );
}
