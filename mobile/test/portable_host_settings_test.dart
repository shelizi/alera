import 'package:alera_mobile/src/features/settings/domain/portable_host_settings.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('includes fx in the supported status integrations', () {
    expect(supportedAgentHooks, contains('fx'));
    expect(agentHookLabels['fx'], 'fx');

    final settings = PortableHostSettings.fromJson(<String, Object?>{
      'agentStatusHooks': <String, Object?>{'fx': true},
    });

    expect(settings.agentStatusHooks['fx'], isTrue);
  });

  test('archive policy and default profile round-trip without inventing legacy fields', () {
    final legacy = PortableHostSettings.fromJson({});
    expect(legacy.autoArchiveWorkspacesAfterDays, isNull);
    expect(legacy.supportsDefaultAgentProfile, isFalse);
    final settings = PortableHostSettings.fromJson({
      'autoArchiveWorkspacesAfterDays': 30,
      'defaultAgentProfileId': 'profile-a',
      'revision': 8,
    });
    expect(settings.autoArchiveWorkspacesAfterDays, 30);
    expect(settings.supportsDefaultAgentProfile, isTrue);
    expect(settings.defaultAgentProfileId, 'profile-a');
    final changed = settings.copyWith(
      autoArchiveWorkspacesAfterDays: 0,
      clearDefaultAgentProfile: true,
    );
    expect(changed.autoArchiveWorkspacesAfterDays, 0);
    expect(changed.defaultAgentProfileId, isNull);
    expect(changed.supportsDefaultAgentProfile, isTrue);
    expect(changed.revision, 8);
    expect(
      PortableHostSettings.fromJson({'defaultAgentProfileId': null})
          .supportsDefaultAgentProfile,
      isTrue,
    );
    expect(
      settings.copyWith(confirmProjectRemoval: false).defaultAgentProfileId,
      'profile-a',
    );
  });
}
