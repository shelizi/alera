import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/workbench/presentation/widgets/agent_run_spinner_scope.dart';
import 'package:alera/src/design_system/feedback/alera_status_dot.dart';
import 'package:flutter/material.dart';

/// Visual state glyph for one agent run: spinner while working, state-colored
/// icon otherwise. Shared by the sidebar agent rows and the compact summary.
///
/// A null [status] renders the idle dot rather than leaving the caller to pick
/// a different widget. Swapping widget types in a slot destroys the element,
/// which restarts the spinner from zero every time an agent starts or stops.
class const AgentRunStateIndicator({
  super.key,
  required final AgentStatusEntry? status,
  final double size = 13,
  this.idleDotActive = false,
}) extends StatelessWidget {
  /// Whether the idle dot shown for a null [status] reads as active.
  final bool idleDotActive;

  @override
  Widget build(BuildContext context) {
    final status = this.status;
    if (status == null) {
      return SizedBox.square(
        dimension: size,
        child: Center(child: AleraStatusDot(active: idleDotActive)),
      );
    }
    final label = agentRunStateLabel(status);
    final color = agentRunStateColor(status);
    return Tooltip(
      message: label,
      child: Semantics(
        label: label,
        child: SizedBox.square(
          dimension: size,
          child: Center(child: _buildIndicator(context, status, color)),
        ),
      ),
    );
  }

  Widget _buildIndicator(
    BuildContext context,
    AgentStatusEntry status,
    Color color,
  ) {
    if (status.shownState == AgentStatusState.working) {
      if (AgentRunSharedSpinner.isAvailable(context)) {
        return AgentRunSharedSpinner(
          size: size - 2,
          color: AleraTokens.warning,
          strokeWidth: 1.7,
        );
      }
      return SizedBox.square(
        dimension: size - 2,
        child: const CircularProgressIndicator(
          strokeWidth: 1.7,
          color: AleraTokens.warning,
        ),
      );
    }
    final icon = status.interrupted == true
        ? AleraIcons.cancel
        : switch (status.shownState) {
            AgentStatusState.done => AleraIcons.success,
            AgentStatusState.waiting ||
            AgentStatusState.blocked => AleraIcons.notifications,
            AgentStatusState.working => AleraIcons.sync, // coverage:ignore-line
            AgentStatusState.unknown => AleraIcons.inactive,
          };
    return Icon(icon, size: size, color: color);
  }
}

Color agentRunStateColor(AgentStatusEntry status) {
  if (status.interrupted == true) {
    return AleraTokens.error;
  }
  return switch (status.shownState) {
    AgentStatusState.working => AleraTokens.warning,
    AgentStatusState.waiting => AleraTokens.warning,
    AgentStatusState.blocked => AleraTokens.error,
    AgentStatusState.done => AleraTokens.success,
    AgentStatusState.unknown => AleraTokens.foregroundMuted,
  };
}

String agentRunStateLabel(AgentStatusEntry status) {
  if (status.interrupted == true) {
    return 'Interrupted';
  }
  return switch (status.shownState) {
    AgentStatusState.working => 'Working',
    AgentStatusState.waiting => 'Needs Confirmation',
    AgentStatusState.blocked => 'Blocked',
    AgentStatusState.done => 'Done',
    AgentStatusState.unknown => 'Status unknown',
  };
}
