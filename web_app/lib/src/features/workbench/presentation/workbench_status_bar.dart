import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/quotas/presentation/quota_bar.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/presentation/branch_control.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The Host, what is left of the plans of its Agents and the current branch
/// along the bottom, in the desktop's order.
class const WorkbenchStatusBar({
  super.key,
  required final String runtimeId,
  required final String hostName,
  required final WorkspaceSummary? workspace,
  required final ValueChanged<String> onOpenWorkspace,
}) extends ConsumerWidget {
  static const _maxHostWidth = 200.0;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final connection = ref.watch(hostConnectionProvider(runtimeId));
    final connected = connection.hasValue && !connection.hasError;
    final status = context.tr(
      connection.isLoading
          ? 'Connecting to {host}'
          : connected
          ? 'Connected to {host}'
          : 'Disconnected from {host}',
      {'host': hostName},
    );
    final steady = connected && !connection.isLoading;
    return Container(
      height: AleraWebTokens.statusBarHeight,
      decoration: const BoxDecoration(
        color: AleraTokens.surface,
        border: Border(top: BorderSide(color: AleraTokens.borderSubtle)),
      ),
      child: Row(
        children: [
          ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: _maxHostWidth),
            child: Tooltip(
              message: status,
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.space12,
                ),
                child: Row(
                  mainAxisSize: .min,
                  spacing: AleraTokens.space8,
                  children: [
                    AleraStatusDot(active: connected),
                    Flexible(
                      child: Text(
                        steady ? hostName : status,
                        overflow: .ellipsis,
                        style: Theme.of(context).textTheme.labelSmall
                            ?.copyWith(color: AleraTokens.foregroundMuted),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
          const VerticalDivider(width: 1, color: AleraTokens.borderSubtle),
          Expanded(child: QuotaBar(runtimeId: runtimeId)),
          if (workspace case final workspace?)
            BranchControl(
              key: ValueKey((runtimeId, workspace.id)),
              runtimeId: runtimeId,
              workspace: workspace,
              onOpenWorkspace: onOpenWorkspace,
            ),
        ],
      ),
    );
  }
}
