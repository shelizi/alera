import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/peer_access/domain/peer_access_status.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('defaults to disabled with empty allowlists and bounded limits', () {
    const settings = PeerAccessSettings();
    expect(settings.enabled, isFalse);
    expect(settings.isOpen, isFalse);
    expect(settings.projectIds, isEmpty);
    expect(settings.profiles, isEmpty);
    expect(settings.maxConcurrent, 2);
    expect(settings.dailyLimit, 20);
  });

  test('round-trips PeerAccessSettings JSON deterministically', () {
    final original = PeerAccessSettings.fromJson(<String, Object?>{
      'enabled': true,
      'projectIds': <String>['proj-b', 'proj-a'],
      'profiles': <String, Object?>{
        'prof-2': <String>['skipPermissions', 'autoApprove'],
        'prof-1': <String>[],
      },
      'maxConcurrent': 4,
      'dailyLimit': 50,
    });
    expect(original.isOpen, isTrue);
    expect(original.toJson(), <String, Object?>{
      'enabled': true,
      'projectIds': <String>['proj-a', 'proj-b'],
      'profiles': <String, List<String>>{
        'prof-1': <String>[],
        'prof-2': <String>['autoApprove', 'skipPermissions'],
      },
      'maxConcurrent': 4,
      'dailyLimit': 50,
    });
    expect(PeerAccessSettings.fromJson(original.toJson()), original);
  });

  test('decodes PeerAccessStatus and mutation results', () {
    final result = PeerAccessMutationResult.fromJson(<String, Object?>{
      'settings': const PeerAccessSettings().toJson(),
      'open': false,
      'cloudEnabled': true,
      'signedIn': true,
      'relay': <String, Object?>{'state': 'connected'},
      'projects': <Object?>[
        <String, Object?>{'id': 'p1', 'name': 'Repo A'},
      ],
      'profiles': <Object?>[
        <String, Object?>{
          'id': 'prof-1',
          'name': 'Codex Dangerous',
          'agentType': 'codex',
          'risks': <String>['neverAsk', 'dangerFullAccess'],
        },
      ],
      'sources': <Object?>[
        <String, Object?>{
          'runtimeId': 'rt-2',
          'name': 'Laptop',
          'publicKey': 'pk-1',
          'state': 'keyChanged',
          'projectIds': <String>['p1'],
          'profileIds': null,
          'approvedAt': '2026-12-29T10:00:00Z',
          'lastSeenAt': null,
        },
      ],
      'question': <String, Object?>{
        'runtimeId': 'rt-3',
        'name': 'Desktop',
        'requestId': 'req-1',
        'code': '123456',
        'expiresAt': '2026-12-30T10:00:00Z',
      },
      'activeWork': <Object?>[
        <String, Object?>{'assignmentId': 'a-1', 'title': 'Fix bug'},
      ],
      'activeWorkAction': 'stop',
      'stoppedAssignmentIds': <String>['a-1'],
      'cancelledWaiting': <Object?>[
        <String, Object?>{'assignmentId': 'a-2'},
      ],
    });
    expect(result.status.relayState, 'connected');
    expect(result.status.sources.single.state, PeerSourceState.keyChanged);
    expect(result.status.question?.code, '123456');
    expect(result.activeWorkAction, 'stop');
    expect(result.stoppedAssignmentIds, <String>['a-1']);
    expect(result.cancelledWaiting, 1);
  });

  test('detects incomplete profile consent and closing transitions', () {
    const profile = PeerAccessProfile(
      id: 'p1',
      name: 'Claude',
      agentType: 'claude',
      risks: <String>['bypassPermissions', 'dontAsk'],
    );
    expect(isPeerProfileConsentComplete(profile, null), isFalse);
    expect(
      isPeerProfileConsentComplete(profile, <String>{'bypassPermissions'}),
      isFalse,
    );
    expect(
      isPeerProfileConsentComplete(profile, <String>{
        'bypassPermissions',
        'dontAsk',
      }),
      isTrue,
    );

    const open = PeerAccessSettings(
      enabled: true,
      projectIds: <String>{'proj-1'},
    );
    expect(isPeerSettingsClosing(open, open.copyWith(enabled: false)), isTrue);
    expect(
      isPeerSettingsClosing(open, open.copyWith(projectIds: <String>{})),
      isTrue,
    );
    expect(isPeerSettingsClosing(open, open.copyWith(dailyLimit: 10)), isFalse);
  });

  test('maps all known risk markers and errors across all four locales', () {
    const markers = <String>[
      'unknownAgent',
      'noKnownApprovals',
      'command:abcdef0123456789',
      'bypassApprovalsAndSandbox',
      'dangerFullAccess',
      'neverAsk',
      'bypassPermissions',
      'dontAsk',
      'allowSkipPermissions',
      'allowAll',
      'autopilot',
      'noAskUser',
      'force',
      'sandboxDisabled',
      'trustWorkspace',
      'skipPermissions',
      'autoApprove',
      'projectTrust',
      'dangerous',
      'smart',
      'smartApprove',
      'acceptEdits',
    ];
    const errorCodes = <String>[
      'peer_settings_changed',
      'project_not_found',
      'profile_not_found',
      'profile_risks_not_confirmed',
      'pairing_expired',
    ];
    const locales = <Locale>[
      Locale('zh', 'TW'),
      Locale('zh', 'CN'),
      Locale('ja', 'JP'),
    ];
    for (final marker in markers) {
      final key = peerRiskDescriptionKey(marker);
      expect(key, isNotNull, reason: marker);
      for (final locale in locales) {
        final translated = AleraLocalizations(locale).translate(key!);
        expect(translated, isNot(key), reason: '$locale missing $key');
        expect(translated, isNot(contains('—')));
      }
    }
    expect(peerRiskDescriptionKey('brandNewUnknownMarker'), isNull);
    for (final code in errorCodes) {
      final key = peerErrorMessageKey(code);
      expect(key, isNotNull, reason: code);
      for (final locale in locales) {
        expect(
          AleraLocalizations(locale).translate(key!),
          isNot(key),
          reason: '$locale missing $key',
        );
      }
    }
    final zhKeys = AleraLocalizations.staticSourceKeysFor(
      AppLanguage.traditionalChinese,
    );
    final cnKeys = AleraLocalizations.staticSourceKeysFor(
      AppLanguage.simplifiedChinese,
    );
    final jaKeys = AleraLocalizations.staticSourceKeysFor(AppLanguage.japanese);
    expect(zhKeys.contains('Other Computers'), isTrue);
    expect(cnKeys.contains('Other Computers'), isTrue);
    expect(jaKeys.contains('Other Computers'), isTrue);
  });
}
