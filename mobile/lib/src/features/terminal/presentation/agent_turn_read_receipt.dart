import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_activity.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_activity_controller.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Tells the Host that a finished turn was seen while [active] shows its
/// terminal, so that desktops and other phones stop calling it unread.
class const AgentTurnReadReceipt({
  super.key,
  required final String hostId,
  required final String tabId,
  required final bool active,
  required final Widget child,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<AgentTurnReadReceipt> createState() =>
      _AgentTurnReadReceiptState();
}

class _AgentTurnReadReceiptState extends ConsumerState<AgentTurnReadReceipt> {
  late final AppLifecycleListener _lifecycle;

  /// A refused change is not repeated until the tab is opened again.
  int? _told;

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(onResume: () => setState(() {}));
  }

  @override
  void didUpdateWidget(AgentTurnReadReceipt oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!oldWidget.active && widget.active) _told = null;
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (widget.active) {
      final provider = mobileAgentActivityControllerProvider(widget.hostId);
      final entry = ref.watch(
        provider.select((activity) => activity.value?[widget.tabId]),
      );
      final lifecycle = WidgetsBinding.instance.lifecycleState;
      if (entry != null &&
          entry.unread &&
          entry.finishedAt != _told &&
          (lifecycle == null || lifecycle == AppLifecycleState.resumed) &&
          ModalRoute.of(context)?.isCurrent != false) {
        _told = entry.finishedAt;
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (!mounted) return;
          unawaited(
            ref.read(provider.notifier).mark(MobileAgentActivityMark.read, [
              entry.turn,
            ]),
          );
        });
      }
    }
    return widget.child;
  }
}
