import 'dart:async';

import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/features/agent_quota/application/agent_quota_providers.dart';
import 'package:alera/src/features/agent_quota/presentation/agent_quota_api_equivalent_cost.dart';
import 'package:alera/src/features/agent_quota/domain/agent_quota.dart';
import 'package:alera/src/features/agent_usage/presentation/agent_usage_dialog.dart';
import 'package:alera/src/features/remote_hosts/application/ssh_target_providers.dart';
import 'package:alera/src/features/remote_hosts/domain/ssh_target.dart';
import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'agent_quota_status_bar_content.dart';
import 'agent_quota_inline_actions.dart';
import 'agent_quota_account_switch.dart';

export 'agent_quota_status_bar_content.dart'
    show AgentQuotaPinToggle, AgentQuotaSnapshotRefresh;

part 'agent_quota_codex_reset.dart';
part 'agent_quota_claude_tui.dart';

class const AgentQuotaStatusBar({super.key, final Widget? trailing})
    extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final hostId = ref.watch(
      workbenchControllerProvider.select(
        (state) => state.activeWorkspace?.hostId ?? 'local',
      ),
    );
    final settings = ref.watch(
      settingsControllerProvider.select(
        (settings) => settings.agents.quotas.forHost(hostId),
      ),
    );
    final quota = ref.watch(agentQuotaStateProvider);
    final state = quota.value;
    void refresh() {
      ref.read(agentQuotaServiceProvider).requestForceRefresh(hostId);
      ref.invalidate(agentQuotaStateProvider);
    }

    Future<void> refreshSnapshot(AgentQuotaSnapshot snapshot) {
      return ref
          .read(agentQuotaStateProvider.notifier)
          .refreshSnapshot(
            hostId: hostId,
            provider: snapshot.provider,
            accountId: snapshot.accountId,
          );
    }

    void togglePinned(String pinKey, bool pinned) {
      unawaited(
        ref
            .read(settingsControllerProvider.notifier)
            .setAgentQuotaPinned(
              hostId: hostId,
              pinKey: pinKey,
              pinned: pinned,
            ),
      );
    }

    final actions = AgentQuotaInlineActions(
      codexReset: _buildCodexReset,
      claudeTui: _buildClaudeTui,
      accountSwitch: _buildAccountSwitch,
      apiEquivalentCost: _buildApiEquivalentCost,
      forecastHistory: (hostId, snapshot, forecast) => ref
          .read(agentQuotaServiceProvider)
          .fetchHistory(hostId: hostId, snapshot: snapshot, forecast: forecast),
      restoreForecast: (hostId, snapshot, forecast) async {
        try {
          await ref
              .read(agentQuotaServiceProvider)
              .restoreForecast(snapshot: snapshot, forecast: forecast);
          ref.invalidate(agentQuotaStateProvider);
        } on Object catch (error) {
          if (!context.mounted) return;
          AleraToast.show(
            context,
            message: error.toString(),
            tone: AleraToastTone.error,
          );
        }
      },
    );

    if (state != null) {
      return AgentQuotaStatusBarView(
        hostId: state.hostId,
        snapshots: state.snapshots,
        settings: settings,
        error: state.error,
        loading: quota.isLoading,
        actions: actions,
        onRefresh: refresh,
        onRefreshSnapshot: refreshSnapshot,
        onTogglePinned: togglePinned,
        onOpenUsage: () => unawaited(openAgentUsageDialog(context)),
        trailing: trailing,
      );
    }
    return quota.when(
      loading: () => AgentQuotaStatusBarView(
        hostId: hostId,
        snapshots: const <AgentQuotaSnapshot>[],
        settings: settings,
        loading: true,
        actions: actions,
        onRefresh: refresh,
        onRefreshSnapshot: refreshSnapshot,
        onTogglePinned: togglePinned,
        onOpenUsage: () => unawaited(openAgentUsageDialog(context)),
        trailing: trailing,
      ),
      error: (error, _) => AgentQuotaStatusBarView(
        hostId: hostId,
        snapshots: const <AgentQuotaSnapshot>[],
        settings: settings,
        error: error.toString(),
        actions: actions,
        onRefresh: refresh,
        onRefreshSnapshot: refreshSnapshot,
        onTogglePinned: togglePinned,
        onOpenUsage: () => unawaited(openAgentUsageDialog(context)),
        trailing: trailing,
      ),
      data: (_) => AgentQuotaStatusBarView(
        hostId: hostId,
        snapshots: const <AgentQuotaSnapshot>[],
        settings: settings,
        loading: true,
        actions: actions,
        onRefresh: refresh,
        onRefreshSnapshot: refreshSnapshot,
        onTogglePinned: togglePinned,
        onOpenUsage: () => unawaited(openAgentUsageDialog(context)),
        trailing: trailing,
      ),
    );
  }
}

// Keep runtime actions outside the library compiled by Flutter web previews.
class const AgentQuotaStatusBarView({
  super.key,
  required super.hostId,
  required super.snapshots,
  required super.settings,
  required super.onRefresh,
  super.onRefreshSnapshot,
  required super.onTogglePinned,
  super.loading,
  super.error,
  super.trailing,
  super.onOpenUsage,
  super.actions = const AgentQuotaInlineActions(
    codexReset: _buildCodexReset,
    claudeTui: _buildClaudeTui,
  ),
}) extends AgentQuotaStatusBarContent;

Widget _buildCodexReset({
  required String hostId,
  required AgentQuotaSnapshot snapshot,
  required bool compact,
}) => _CodexResetCreditsPanel(
  hostId: hostId,
  snapshot: snapshot,
  compact: compact,
);

Widget _buildClaudeTui({
  required String hostId,
  required AgentQuotaSnapshot snapshot,
  required bool compact,
}) => _ClaudeTryWithTuiButton(hostId: hostId, snapshot: snapshot);

Widget _buildApiEquivalentCost({
  required String hostId,
  required AgentQuotaSnapshot snapshot,
  required bool compact,
}) => AgentQuotaApiEquivalentCost(hostId: hostId, snapshot: snapshot);

Widget _buildAccountSwitch({
  required String hostId,
  required AgentQuotaSnapshot snapshot,
  required bool compact,
}) => AgentQuotaAccountSwitch(hostId: hostId, provider: snapshot.provider);
