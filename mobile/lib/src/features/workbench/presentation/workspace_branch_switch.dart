import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_branch_picker.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Both the sidebar and Source Control use the same exact-workspace switch.
Future<WorkspaceSummary?> showSwitchWorkspaceBranch(
  BuildContext context,
  WidgetRef ref, {
  required String hostId,
  required WorkspaceSummary workspace,
}) async {
  final client = await ref.read(workspaceClientProvider(hostId).future);
  if (client is! MobileWorkspaceBranchSwitchClient ||
      !(client as MobileWorkspaceBranchSwitchClient)
          .supportsWorkspaceBranchSwitch) {
    throw UnsupportedError('Update the Host for in-place branch switching.');
  }
  final workspaces = await client.listWorkspaces();
  final observed = workspaces
      .where((item) => item.id == workspace.id)
      .singleOrNull;
  if (observed == null ||
      observed.projectId != workspace.projectId ||
      observed.path != workspace.path ||
      observed.branch != workspace.branch ||
      observed.branch == null ||
      observed.isArchived ||
      observed.status != 'active') {
    throw StateError('Workspace changed. Refresh before switching.');
  }
  final branches = await client.listBranches(observed.projectId);
  if (branches.projectId != observed.projectId) {
    throw StateError('Host returned branches for a different project.');
  }
  if (!context.mounted) return null;
  final branch = await chooseWorkspaceBranch(
    context,
    projectId: observed.projectId,
    localBranches: branches.localBranches,
    workspaces: workspaces,
    currentBranch: observed.branch,
    switchInPlace: true,
    favoritesClient: client is MobileProjectBranchFavoritesClient
        ? client as MobileProjectBranchFavoritesClient
        : null,
  );
  if (!context.mounted || branch == null || branch == observed.branch) {
    return null;
  }
  final approved = await showDialog<bool>(
    context: context,
    builder: (context) => AleraConfirmDialog(
      cancelLabel: mobileText(context, 'Cancel'),
      title: mobileText(context, 'Switch branch in place?'),
      message: mobileText(
        context,
        'Switch "{name}" from {from} to {to} in the same worktree? Existing terminals remain open and will use the changed working directory. Conflicting local changes are not overwritten.',
        {'name': observed.name, 'from': observed.branch, 'to': branch},
      ),
      confirmLabel: mobileText(context, 'Switch'),
    ),
  );
  if (!context.mounted || approved != true) return null;
  final controller = ref.read(workspaceListControllerProvider(hostId).notifier);
  final result = await controller.switchWorkspaceBranch(observed, branch);
  if (context.mounted) {
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(
        content: MobileText(
          'Switched to {branch}',
          values: {'branch': result.branch},
        ),
      ),
    );
  }
  return result;
}
