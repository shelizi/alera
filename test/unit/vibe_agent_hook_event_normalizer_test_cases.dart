part of 'agent_hook_event_normalizer_test.dart';

void _registerVibeAgentHookEventNormalizerTests() {
  NormalizedAgentStatus? normalize(
    String name, [
    Map<String, Object?> payload = const <String, Object?>{},
  ]) => normalizeAgentHookEvent(
    _event(agentType: .vibe, hookEventName: name, payload: payload),
  );

  test('normalizes a Mistral Vibe turn', () {
    final start = normalize('pre_agent', {'prompt': 'ship it'});
    expect(start?.state, AgentStatusState.working);
    expect(start?.prompt, 'ship it');

    final tool = normalize('pre_tool', {
      'tool_name': 'file_system.bash',
      'tool_input': {'command': 'ls'},
    });
    expect(tool?.state, AgentStatusState.working);
    expect(tool?.toolName, 'file_system.bash');
    expect(tool?.toolInput, 'ls');

    final end = normalize('post_agent', {'response_text': 'shipped'});
    expect(end?.state, AgentStatusState.done);
    expect(end?.lastAssistantMessage, 'shipped');
    expect(end?.interrupted, isNull);
  });

  test('maps Mistral Vibe notifications by type', () {
    NormalizedAgentStatus? notification(String type) => normalize(
      'notification',
      {'notification_type': type, 'message': 'Vibe text'},
    );
    expect(notification('approval_requested')?.state, AgentStatusState.waiting);
    expect(notification('question_asked')?.state, AgentStatusState.waiting);
    expect(notification('question_asked')?.prompt, isEmpty);
    expect(notification('turn_failed')?.state, AgentStatusState.done);
    expect(notification('turn_failed')?.interrupted, isTrue);
    expect(notification('turn_completed'), isNull);
  });

  test('recognizes Mistral Vibe session boundaries', () {
    AgentHookEvent event(String name) => _event(
      agentType: .vibe,
      hookEventName: name,
      payload: const <String, Object?>{},
    );
    expect(normalize('session_start'), isNull);
    expect(isAgentNewTurnHookEvent(event('pre_agent')), isTrue);
    expect(isAgentSessionCloseHookEvent(event('session_end')), isTrue);
  });
}
