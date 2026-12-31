import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/design_system/layout/workspace_panel_scope.dart';
import 'package:alera_mobile/src/features/quotas/application/agent_quota_controller.dart';
import 'package:alera_mobile/src/features/quotas/presentation/agent_quotas_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The quota page of the workspace side panel.
class const AgentQuotasPanel({super.key, required final String hostId})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    // The panel keeps visited pages mounted. Riverpod pauses consumers with the
    // ticker, so a hidden page keeps its cards but stops the periodic fetch.
    return TickerMode(
      enabled: WorkspacePanelScope.watchIsCurrent(context),
      child: Column(
        children: <Widget>[
          _QuotaPanelHeader(hostId: hostId),
          Expanded(child: AgentQuotasView(hostId: hostId, dense: true)),
        ],
      ),
    );
  }
}

class const _QuotaPanelHeader({required final String hostId})
    extends ConsumerStatefulWidget {
  @override
  ConsumerState<_QuotaPanelHeader> createState() => _QuotaPanelHeaderState();
}

class _QuotaPanelHeaderState extends ConsumerState<_QuotaPanelHeader> {
  Timer? _relativeTimeTimer;
  var _tickerEnabled = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final tickerEnabled = TickerMode.valuesOf(context).enabled;
    if (tickerEnabled == _tickerEnabled &&
        (_relativeTimeTimer != null) == tickerEnabled) {
      return;
    }
    _tickerEnabled = tickerEnabled;
    _relativeTimeTimer?.cancel();
    _relativeTimeTimer = tickerEnabled
        ? Timer.periodic(const Duration(seconds: 1), (_) {
            if (mounted && _tickerEnabled) setState(() {});
          })
        : null;
  }

  @override
  void dispose() {
    _relativeTimeTimer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final quotas = ref.watch(agentQuotaControllerProvider(widget.hostId));
    return WorkspacePanelBar(
      title: mobileText(context, 'Quotas'),
      detail: switch (quotas.value) {
        final value? => quotaRelativeTime(context, value.fetchedAt),
        null => null,
      },
      actions: <Widget>[
        IconButton(
          tooltip: mobileText(context, 'Refresh Quotas'),
          onPressed: quotas.isLoading
              ? null
              : ref
                    .read(agentQuotaControllerProvider(widget.hostId).notifier)
                    .refresh,
          icon: const Icon(Icons.refresh),
        ),
      ],
    );
  }
}
