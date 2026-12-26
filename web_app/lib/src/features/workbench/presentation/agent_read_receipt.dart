import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/agent_activity.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Marks the finished turn of an Agent as read once its terminal is really in
/// front of the user, which a page in a hidden browser tab is not.
class const AgentReadReceipt({
  super.key,
  required final String runtimeId,
  required final String tabId,
  required final bool visible,
  required final Widget child,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<AgentReadReceipt> createState() => _AgentReadReceiptState();
}

class _AgentReadReceiptState extends ConsumerState<AgentReadReceipt> {
  late final _lifecycle = AppLifecycleListener(
    onStateChange: (_) => setState(() {}),
  );

  /// The last turn reported, so that a Host refusing it is not asked again and
  /// again, and so that marking it unread by hand holds.
  MobileAgentTurn? _reported;

  @override
  void initState() {
    super.initState();
    _lifecycle;
  }

  @override
  void didUpdateWidget(AgentReadReceipt old) {
    super.didUpdateWidget(old);
    if (old.tabId != widget.tabId || widget.visible && !old.visible) {
      _reported = null;
    }
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final entry = ref.watch(
      agentActivityProvider(widget.runtimeId)
          .select((activity) => activity.value?[widget.tabId]),
    );
    final state = WidgetsBinding.instance.lifecycleState;
    if (entry != null &&
        entry.unread &&
        entry.turn != _reported &&
        widget.visible &&
        (state == null || state == .resumed)) {
      final turn = _reported = entry.turn;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        unawaited(
          ref.read(agentActivityProvider(widget.runtimeId).notifier).mark(
            .read,
            [turn],
          ),
        );
      });
    }
    return widget.child;
  }
}
