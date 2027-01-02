import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/workbench/application/workspace_agent_run_groups.dart';
import 'package:alera/src/features/workbench/presentation/widgets/agent_run_spinner_scope.dart';
import 'package:flutter/material.dart';

/// State glyph for one [WorkspaceAgentGroupKind]. The icon strip, the
/// detailed rows and the project header badge share this mapping so a glyph
/// means the same thing in all of them.
class const WorkspaceAgentGroupGlyph({
  super.key,
  required final WorkspaceAgentGroupKind kind,
  this.size = 11,
}) extends StatelessWidget {
  final double size;

  @override
  Widget build(BuildContext context) {
    return SizedBox.square(
      dimension: size,
      child: Center(child: _buildGlyph(context)),
    );
  }

  Widget _buildGlyph(BuildContext context) {
    if (kind == WorkspaceAgentGroupKind.working) {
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
    final (icon, color) = switch (kind) {
      WorkspaceAgentGroupKind.waiting => (
        AleraIcons.notifications,
        AleraTokens.warning,
      ),
      WorkspaceAgentGroupKind.blocked => (
        AleraIcons.notifications,
        AleraTokens.error,
      ),
      WorkspaceAgentGroupKind.interrupted => (
        AleraIcons.cancel,
        AleraTokens.error,
      ),
      // An unread completion is still an attention state, so it borrows the
      // warning tint instead of the done green.
      WorkspaceAgentGroupKind.doneUnacked => (
        AleraIcons.success,
        AleraTokens.warning,
      ),
      WorkspaceAgentGroupKind.working => (
        AleraIcons.sync,
        AleraTokens.warning,
      ), // coverage:ignore-line
      WorkspaceAgentGroupKind.done => (AleraIcons.success, AleraTokens.success),
      WorkspaceAgentGroupKind.unknown => (
        AleraIcons.inactive,
        AleraTokens.foregroundMuted,
      ),
    };
    return Icon(icon, size: size, color: color);
  }
}

/// One [WorkspaceAgentGroupKind] glyph plus its run count.
class const WorkspaceAgentGroupCount({
  super.key,
  required final WorkspaceAgentGroupKind kind,
  required final int count,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Row(
      mainAxisSize: .min,
      children: <Widget>[
        WorkspaceAgentGroupGlyph(kind: kind),
        const SizedBox(width: AleraTokens.space2),
        Text(
          '$count',
          style: theme.textTheme.labelSmall?.copyWith(
            color: AleraTokens.foregroundMuted,
            fontWeight: .w600,
          ),
        ),
      ],
    );
  }
}

/// Tooltip label for a group kind; mirrors the per-run state label.
String workspaceAgentGroupLabel(WorkspaceAgentGroupKind kind) {
  return switch (kind) {
    WorkspaceAgentGroupKind.waiting => 'Needs Confirmation',
    WorkspaceAgentGroupKind.blocked => 'Blocked',
    WorkspaceAgentGroupKind.interrupted => 'Interrupted',
    WorkspaceAgentGroupKind.doneUnacked => 'Done (Unread)',
    WorkspaceAgentGroupKind.working => 'Working',
    WorkspaceAgentGroupKind.done => 'Done',
    WorkspaceAgentGroupKind.unknown => 'Status unknown',
  };
}
