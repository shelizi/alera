import 'package:alera/src/features/configuration_sync/domain/lead_settings_review.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  LeadSettingsAgent? agent(Object? json) => LeadSettingsAgent.fromJson(json);

  test('reads the agent of a setting as the host names it', () {
    final difference = LeadSettingsDifference.fromJson({
      'id': 'agent',
      'localAgent': {'provider': 'claude', 'readiness': 'ready'},
      'sharedAgent': {
        'provider': 'codex',
        'model': 'large',
        'effort': 'high',
        'readiness': 'modelMissing',
      },
    });
    expect(difference.localAgent?.model, isNull);
    expect(difference.localAgent?.readiness, LeadAgentReadiness.ready);
    final shared = difference.sharedAgent!;
    expect(
      (shared.provider, shared.model, shared.effort, shared.readiness),
      ('codex', 'large', 'high', LeadAgentReadiness.modelMissing),
    );
  });

  test('an agent without a provider is none, an unknown state is ready', () {
    expect(agent(null), isNull);
    expect(agent({'model': 'large'}), isNull);
    expect(
      agent({'provider': 'codex', 'readiness': 'later'})?.readiness,
      LeadAgentReadiness.ready,
    );
  });
}
