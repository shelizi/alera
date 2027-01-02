import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_mobile/remote_client.dart';

/// What an Agent in the sidebar is doing, the most urgent first.
enum SidebarAgentState(final String label) {
  waiting('Needs Confirmation'),
  blocked('Blocked'),
  interrupted('Interrupted'),
  doneUnread('Done (Unread)'),
  working('Working'),
  done('Done'),
  unknown('Status unknown'),
}

/// An Agent of a workspace, with whether anybody has seen its result.
class const SidebarAgent({
  required final AgentPresenceSummary presence,
  required final SidebarAgentState state,

  /// The title of its tab, when the Host told it.
  final String title = '',
}) {
  /// [activity] is null with a Host that does not keep what has been read.
  factory of(
    AgentPresenceSummary presence,
    Map<String, MobileAgentActivity>? activity,
  ) {
    final turn = activity?[presence.tabId];
    return SidebarAgent(
      presence: presence,
      title: turn?.title.trim() ?? '',
      state: switch (workspaceAgentGroupKind(presence)) {
        .waiting => .waiting,
        .blocked => .blocked,
        .interrupted => .interrupted,
        .working => .working,
        .unknown => .unknown,
        // The list of finished turns may be behind by a moment.
        .done =>
          turn != null &&
                  turn.finishedAt >= presence.stateStartedMicroseconds &&
                  turn.unread
              ? .doneUnread
              : .done,
      },
    );
  }

  String get tabId => presence.tabId;

  String get name => agentDisplayName(presence.agentType);

  /// The line in the list: what it does now, or else its last answer.
  String description(Translate tr) {
    if (state == .working) {
      final tool = presence.toolName?.trim() ?? '';
      final input = presence.toolInput?.trim() ?? '';
      if (tool.isNotEmpty) return input.isEmpty ? tool : '$tool: $input';
    }
    final answer = presence.lastAssistantMessage?.trim() ?? '';
    return answer.isEmpty
        ? '$name · ${tr(state.label)}'
        : agentPreviewText(answer);
  }

  String tooltip(Translate tr) {
    final overview = presence.contextOverview;
    final goal = overview?.goal ?? '';
    final summary = overview?.overallSummary ?? '';
    final report = overview?.reportSummary ?? '';
    final progress = overview?.progress ?? '';
    return [
      '$name · ${tr(state.label)}',
      if (goal.isNotEmpty)
        tr('Overall Objective: {text}', {'text': goal})
      else if (title.isNotEmpty)
        title,
      if (summary.isNotEmpty)
        tr('Overall Progress Summary: {text}', {'text': summary}),
      if (report.isNotEmpty)
        tr('Latest Report · AI Summary: {text}', {'text': report})
      else if (progress.isNotEmpty)
        tr('Latest Report · Original Reply: {text}', {'text': progress}),
    ].join('\n\n');
  }
}

/// How many of [agents] are in each state, in the order they are shown.
Map<SidebarAgentState, int> countSidebarAgents(Iterable<SidebarAgent> agents) {
  final counts = <SidebarAgentState, int>{};
  for (final agent in agents) {
    counts[agent.state] = (counts[agent.state] ?? 0) + 1;
  }
  return {for (final state in SidebarAgentState.values) state: ?counts[state]};
}
