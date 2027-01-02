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
    expect(settings.dailyLimit, 100);
  });

  test('all Agents leaves out one that was not confirmed', () {
    const settings = PeerAccessSettings(allProjects: true, allAgents: true);
    const safe = PeerAccessProfile(id: 'a', name: 'A', agentType: 'codex');
    const risky = PeerAccessProfile(
      id: 'b',
      name: 'B',
      agentType: 'codex',
      risks: <String>['neverAsk'],
    );
    expect(settings.offersProject('added-later'), isTrue);
    expect(settings.allowsProfile(safe), isTrue);
    expect(settings.allowsProfile(risky), isFalse);
    final agreed = settings.agreeingTo(<PeerAccessProfile>[risky]);
    expect(agreed.allowsProfile(risky), isTrue);
    expect(PeerAccessSettings.fromJson(agreed.toJson()), agreed);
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

  test('compares and hashes settings by their content', () {
    PeerAccessSettings settings({
      Set<String> projects = const <String>{'a', 'b'},
      Map<String, Set<String>> profiles = const <String, Set<String>>{
        'p': <String>{'neverAsk', 'smart'},
      },
    }) => PeerAccessSettings(
      enabled: true,
      projectIds: projects,
      profiles: profiles,
    );
    final original = settings();
    final reordered = settings(
      projects: <String>{'b', 'a'},
      profiles: <String, Set<String>>{
        'p': <String>{'smart', 'neverAsk'},
      },
    );
    expect(original == original, isTrue);
    expect(reordered, original);
    expect(reordered.hashCode, original.hashCode);
    expect(original, isNot(original.copyWith(dailyLimit: 1)));
    expect(original, isNot(settings(projects: <String>{'a', 'c'})));
    expect(
      original,
      isNot(settings(profiles: const <String, Set<String>>{'q': <String>{}})),
    );
    expect(
      original,
      isNot(
        settings(
          profiles: const <String, Set<String>>{
            'p': <String>{'neverAsk', 'force'},
          },
        ),
      ),
    );
    expect(original.copyWith(), original);
  });

  test('reads the wire names of states and decisions', () {
    for (final state in PeerSourceState.values) {
      expect(PeerSourceState.fromWire(state.wireName), state);
    }
    expect(PeerSourceState.fromWire('later'), PeerSourceState.revoked);
    expect(PeerActiveWorkDecision.stop.wireName, 'stop');
    expect(PeerActiveWorkDecision.keep.wireName, 'keep');
  });

  test('decodes audit records and refuses malformed ones', () {
    const json = <String, Object?>{
      'at': '2026-12-30T10:00:00Z',
      'runtimeId': 'rt-2',
      'name': 'Laptop',
      'action': 'start',
      'workId': 'a-1',
      'outcome': 'refused',
      'reason': 'dailyLimit',
    };
    final record = PeerAuditRecord.fromJson(json);
    expect(record.at, DateTime.utc(2026, 12, 30, 10));
    expect(record.runtimeId, 'rt-2');
    expect(record.name, 'Laptop');
    expect(record.action, 'start');
    expect(record.workId, 'a-1');
    expect(record.outcome, 'refused');
    expect(record.reason, 'dailyLimit');
    final short = PeerAuditRecord.fromJson(<String, Object?>{
      ...json,
      'workId': null,
      'reason': null,
    });
    expect(short.workId, isNull);
    expect(short.reason, isNull);
    for (final wrong in <Map<String, Object?>>[
      <String, Object?>{...json, 'outcome': null},
      <String, Object?>{...json, 'at': 'yesterday'},
    ]) {
      expect(() => PeerAuditRecord.fromJson(wrong), throwsFormatException);
    }
  });

  test('refuses malformed payloads and skips malformed work', () {
    const source = <String, Object?>{
      'runtimeId': 'rt-2',
      'name': 'Laptop',
      'publicKey': 'pk-1',
      'approvedAt': '2026-12-29T10:00:00Z',
    };
    const question = <String, Object?>{
      'runtimeId': 'rt-3',
      'name': 'Desktop',
      'requestId': 'req-1',
      'code': '123456',
      'expiresAt': '2026-12-30T10:00:00Z',
    };
    const nothing = <String, Object?>{};
    for (final decode in <Object? Function()>[
      () => PeerAccessSettings.fromJson(nothing),
      () => PeerAccessProject.fromJson(nothing),
      () => PeerAccessProfile.fromJson(nothing),
      () => PeerSource.fromJson(nothing),
      () => PeerSource.fromJson(<String, Object?>{
        ...source,
        'approvedAt': 'yesterday',
      }),
      () => PeerPairingQuestion.fromJson(nothing),
      () => PeerPairingQuestion.fromJson(<String, Object?>{
        ...question,
        'expiresAt': 'tomorrow',
      }),
      () => PeerAccessStatus.fromJson(nothing),
    ]) {
      expect(decode, throwsFormatException);
    }
    final seen = PeerSource.fromJson(<String, Object?>{
      ...source,
      'profileIds': <String>['prof-1'],
      'lastSeenAt': '2026-12-30T10:00:00Z',
    });
    expect(seen.projectIds, isNull);
    expect(seen.profileIds, <String>{'prof-1'});
    expect(seen.lastSeenAt, DateTime.utc(2026, 12, 30, 10));

    final result = PeerAccessMutationResult.fromJson(<String, Object?>{
      'settings': const PeerAccessSettings().toJson(),
      'activeWork': <Object?>[
        'text',
        <String, Object?>{'assignmentId': ''},
        <String, Object?>{'assignmentId': 'a-1'},
      ],
    });
    expect(result.activeWork.single.assignmentId, 'a-1');
    expect(result.activeWork.single.title, isNull);
    expect(result.status.relayState, 'disabled');
    expect(result.status.projects, isEmpty);
    expect(
      const PeerAccessProfile(id: 'p', name: 'P', agentType: 'codex').hasRisks,
      isFalse,
    );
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
      isFalse,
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
