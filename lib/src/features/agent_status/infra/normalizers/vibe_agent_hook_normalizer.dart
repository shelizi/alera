part of '../agent_hook_event_normalizer.dart';

const _vibeAgentHookAdapter = _VibeAgentHookAdapter();

final class _VibeAgentHookAdapter extends _AgentHookAdapter {
  const _VibeAgentHookAdapter();

  @override
  AgentStatusState? normalizeState(
    AgentHookEvent event,
    String eventName,
    String? toolName,
    AgentStatusEntry? previous,
  ) {
    return switch (eventName) {
      'pre_tool' when _isHumanInputTool(toolName) => AgentStatusState.waiting,
      'pre_agent' ||
      'pre_llm' ||
      'pre_tool' ||
      'post_tool' => AgentStatusState.working,
      'notification' => switch (event.payload['notification_type']) {
        'approval_requested' || 'question_asked' => AgentStatusState.waiting,
        'turn_failed' => AgentStatusState.done,
        _ => null,
      },
      'post_agent' || 'session_end' => AgentStatusState.done,
      _ => null,
    };
  }

  @override
  bool isNewTurn(String eventName) => eventName == 'pre_agent';

  @override
  bool isSessionClose(String eventName) => eventName == 'session_end';

  @override
  bool isToolEvent(String eventName) =>
      eventName == 'pre_tool' || eventName == 'post_tool';

  // A notification carries a `message` that is Vibe's text, not the user's.
  @override
  String promptForEvent(AgentHookEvent event, String eventName) =>
      eventName == 'pre_agent' ? _extractPrompt(event.payload) : '';

  @override
  String? assistantText(AgentHookEvent event, String eventName) =>
      eventName == 'post_agent'
      ? _readFirstString(event.payload, const <String>['response_text'])
      : null;

  @override
  bool isInterrupted(AgentHookEvent event, String eventName) =>
      eventName == 'notification';
}
