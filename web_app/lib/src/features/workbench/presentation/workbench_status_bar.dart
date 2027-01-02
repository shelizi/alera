import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/quotas/presentation/quota_bar.dart';
import 'package:alera_web/src/features/workbench/presentation/branch_control.dart';
import 'package:alera_web/src/features/workbench/presentation/host_menu.dart';
import 'package:flutter/material.dart';

/// The Host switcher, what is left of the plans of its Agents and the current
/// branch along the bottom, in the desktop's order.
class const WorkbenchStatusBar({
  super.key,
  required final CloudRuntimeProfile host,
  required final ValueChanged<CloudRuntimeProfile> onHostSelected,
  required final VoidCallback onManageHosts,
  required final WorkspaceSummary? workspace,
  required final ValueChanged<String> onOpenWorkspace,
  final ValueChanged<String>? onOpenCommitGraph,
}) extends StatelessWidget {
  static const _maxHostWidth = 200.0;

  @override
  Widget build(BuildContext context) {
    final runtimeId = host.id;
    return Container(
      height: AleraWebTokens.statusBarHeight,
      decoration: const BoxDecoration(
        color: AleraTokens.surface,
        border: Border(top: BorderSide(color: AleraTokens.borderSubtle)),
      ),
      child: Row(
        children: [
          HostMenu(
            host: host,
            onSelected: onHostSelected,
            onManage: onManageHosts,
            maxWidth: _maxHostWidth,
          ),
          const VerticalDivider(width: 1, color: AleraTokens.borderSubtle),
          Expanded(child: QuotaBar(runtimeId: runtimeId)),
          if (workspace case final workspace?)
            Flexible(
              fit: .loose,
              child: BranchControl(
                key: ValueKey((runtimeId, workspace.id)),
                runtimeId: runtimeId,
                workspace: workspace,
                onOpenWorkspace: onOpenWorkspace,
                onOpenCommitGraph: onOpenCommitGraph == null
                    ? null
                    : () => onOpenCommitGraph!(workspace.id),
              ),
            ),
        ],
      ),
    );
  }
}
