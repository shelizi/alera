import 'dart:isolate';

import 'package:alera_configuration/alera_configuration.dart';
import 'package:test/test.dart';

ConfigurationDocument doc(int font) =>
    ConfigurationDocument.empty().withBlocks({
      'desktop': {'font': font},
    });

class Cloud implements ConfigurationCloud {
  ConfigurationRevision? current;
  ConfigurationRevision? historical;
  bool loseResponse = false;
  bool offline = false;
  int writes = 0;
  final operations = <String, ConfigurationRevision>{};
  @override
  Future<ConfigurationRevision?> head() async {
    if (offline) throw StateError('Offline');
    return current;
  }

  @override
  Future<List<JsonMap>> history() async => [];
  @override
  Future<ConfigurationRevision> revision(int value) async =>
      historical ?? current!;
  @override
  Future<ConfigurationRevision> publish(JsonMap operation) async {
    final id = operation['operationId'] as String;
    if (operations.containsKey(id)) return operations[id]!;
    if (current?.revision != operation['expectedRevision'])
      throw StateError('Conflict');
    current = ConfigurationRevision(
      revision: (current?.revision ?? 0) + 1,
      document: ConfigurationDocument(jsonMap(operation['document'])),
    );
    operations[id] = current!;
    writes++;
    if (loseResponse) {
      loseResponse = false;
      throw StateError('Lost response');
    }
    return current!;
  }
}

class Target implements ConfigurationLocalTarget {
  ConfigurationDocument document = doc(12);
  ConfigurationDocument? backup;
  ConfigurationRevision? base;
  JsonMap? pending;
  @override
  String get label => 'Device';
  @override
  Set<String> get ownedBlocks => {'desktop'};
  @override
  Future<ConfigurationLocalSnapshot> read() async => ConfigurationLocalSnapshot(
    document: document,
    fingerprint: document.digest,
    base: base,
    pending: pending,
  );
  @override
  Future<void> apply({
    required ConfigurationDocument document,
    required String expectedFingerprint,
    required ConfigurationRevision? base,
    required JsonMap? pending,
  }) async {
    if (expectedFingerprint != this.document.digest)
      throw StateError('Local changed');
    backup = this.document;
    this.document = document;
    this.base = base;
    this.pending = pending;
  }

  @override
  Future<void> published(
    String operationId,
    ConfigurationRevision revision,
  ) async {
    if (pending?['operationId'] != operationId)
      throw StateError('Pending changed');
    base = revision;
    pending = null;
  }
}

// ReceivePort is intentionally unsendable, like a production HTTP client or
// live Runtime connection. Neither it nor its owning service may enter Isolate.run.
class LiveCloud extends Cloud {
  final connection = ReceivePort();
}

class LiveTarget extends Target {
  final connection = ReceivePort();
}

class PhoneTarget extends Target {
  @override
  Set<String> get ownedBlocks => {'mobile'};
}

JsonMap editorFields(ConfigurationDocument document) =>
    jsonMap(jsonMap(jsonMap(document.json['desktop'])['settings'])['editor']);

void main() {
  test('phone reviews only shared editor leaves and preserves remote desktop siblings', () async {
    final cloud = Cloud()
      ..current = ConfigurationRevision(
        revision: 2,
        document: ConfigurationDocument.empty().withBlocks({
          'desktop': {
            'settings': {
              'terminal': {'fontSize': 20},
              'general': {'showTrayIcon': true},
              'editor': {
                'tabSize': 4,
                'autosaveEnabled': false,
                'autosaveDelaySeconds': 2,
              },
            },
          },
        }),
      );
    final target = PhoneTarget()
      ..document = ConfigurationDocument.empty().withBlocks({
        'desktop': {
          'settings': {
            'terminal': {'fontSize': 8, 'fontFamily': 'local only'},
            'editor': {'tabSize': 2, 'themeName': 'local only'},
          },
        },
      });
    final sync = ConfigurationSyncService(
      cloud: cloud,
      target: target,
      preferencesOnly: true,
      privateOrigin: 'https://private.example.test',
      additionalPrivatePreferencePaths: sharedEditorPreferencePaths,
    );
    final review = await sync.review();
    expect(
      review.merge.differences.map((d) => d.path.join('/')),
      unorderedEquals(sharedEditorPreferencePaths),
    );
    for (final difference in review.merge.differences) {
      difference.choice = difference.path.last == 'tabSize'
          ? ConfigurationChoice.local
          : ConfigurationChoice.remote;
    }
    await sync.apply(review, upload: true);
    expect(editorFields(cloud.current!.document), {
      'tabSize': 2,
      'autosaveEnabled': false,
      'autosaveDelaySeconds': 2,
    });
    final remoteSettings = jsonMap(
      jsonMap(cloud.current!.document.json['desktop'])['settings'],
    );
    expect(remoteSettings['terminal'], {'fontSize': 20});
    expect(remoteSettings['general'], {'showTrayIcon': true});
    final localSettings = jsonMap(
      jsonMap(target.document.json['desktop'])['settings'],
    );
    expect(localSettings['terminal'], {
      'fontSize': 8,
      'fontFamily': 'local only',
    });
    expect(editorFields(target.document)['themeName'], 'local only');
    expect(editorFields(target.document)['tabSize'], 2);
  });

  test('partial ownership restores old editor values without restoring other desktop leaves', () async {
    ConfigurationDocument prefs(int? tab, int font) =>
        ConfigurationDocument.empty().withBlocks({
          'desktop': {
            'settings': {
              'terminal': {'fontSize': font},
              if (tab != null) 'editor': {'tabSize': tab},
            },
          },
        });
    final cloud = Cloud()
      ..current = ConfigurationRevision(revision: 2, document: prefs(4, 20))
      ..historical = ConfigurationRevision(
        revision: 1,
        document: prefs(null, 12),
      );
    final target = PhoneTarget()
      ..document = prefs(4, 8)
      ..base = cloud.current;
    final sync = ConfigurationSyncService(
      cloud: cloud,
      target: target,
      preferencesOnly: true,
      privateOrigin: 'https://private.example.test',
      additionalPrivatePreferencePaths: sharedEditorPreferencePaths,
    );
    final review = await sync.review(historicalRevision: 1);
    review.merge.chooseAll(ConfigurationChoice.remote);
    await sync.apply(review, upload: true);
    expect(cloud.current!.revision, 3);
    expect(editorFields(cloud.current!.document), isEmpty);
    expect(
      jsonMap(
        jsonMap(cloud.current!.document.json['desktop'])['settings'],
      )['terminal'],
      {'fontSize': 20},
    );
    expect(
      jsonMap(jsonMap(target.document.json['desktop'])['settings'])['terminal'],
      {'fontSize': 8},
    );
  });

  test('additional preference ownership cannot name a parent or non-allowlisted leaf', () async {
    for (final invalid in [
      'desktop/settings/editor',
      'desktop/settings/editor/themeName',
    ]) {
      final sync = ConfigurationSyncService(
        cloud: Cloud(),
        target: PhoneTarget(),
        preferencesOnly: true,
        additionalPrivatePreferencePaths: {invalid},
      );
      await expectLater(sync.review(), throwsArgumentError);
    }
  });

  test(
    'sync isolates never capture a live transport or local target',
    () async {
      for (final privateOnly in [false, true]) {
        final cloud = LiveCloud();
        final target = LiveTarget()
          ..document = ConfigurationDocument.empty().withBlocks({
            'desktop': {
              'settings': {
                'terminal': {'fontSize': 18},
              },
            },
          });
        try {
          final service = ConfigurationSyncService(
            cloud: cloud,
            target: target,
            preferencesOnly: privateOnly,
            privateOrigin: 'https://private.example.test',
          );
          final review = await service.review();
          review.merge.chooseAll(.local);
          await service.apply(review, upload: true);
          expect(cloud.current!.document.json['desktop'], {
            'settings': {
              'terminal': {'fontSize': 18},
            },
          });
          expect(target.pending, isNull);
        } finally {
          cloud.connection.close();
          target.connection.close();
        }
      }
    },
  );

  test(
    'restoring history preserves newer opaque fields and appends a revision',
    () async {
      final old = ConfigurationRevision(
        revision: 1,
        document: ConfigurationDocument.empty().withBlocks({
          'desktop': {
            'settings': {
              'terminal': {'fontSize': 12.0},
            },
          },
        }),
      );
      final latest = ConfigurationRevision(
        revision: 3,
        document: ConfigurationDocument.empty().withBlocks({
          'desktop': {
            'future': true,
            'settings': {
              'terminal': {'fontSize': 20.0, 'futureField': 'keep'},
              'futureSection': [1],
            },
          },
          'mobile': {'futurePhoneSetting': true},
        }),
      );
      final cloud = Cloud()
        ..current = latest
        ..historical = old;
      final target = Target()
        ..document = latest.document
        ..base = latest;
      final sync = ConfigurationSyncService(cloud: cloud, target: target);
      final review = await sync.review(historicalRevision: 1);
      review.merge.chooseAll(.remote);
      await sync.apply(review, upload: true);
      expect(cloud.current!.revision, 4);
      final desktop = jsonMap(target.document.json['desktop']);
      expect(desktop['future'], true);
      expect(jsonMap(desktop['settings'])['terminal'], {
        'fontSize': 12.0,
        'futureField': 'keep',
      });
      expect(jsonMap(desktop['settings'])['futureSection'], [1]);
      expect(target.document.json['mobile'], {'futurePhoneSetting': true});
    },
  );
  test(
    'error recovery never gives an old proposal a new fingerprint',
    () async {
      final cloud = Cloud();
      final target = Target();
      final sync = ConfigurationSyncService(cloud: cloud, target: target);
      final original = await sync.review();
      target.document = doc(22);
      target.pending = {'operationId': 'pending'};
      cloud.offline = true;
      final recovered = await sync.recoverReview(original);
      expect(recovered.local.fingerprint, original.local.fingerprint);
      expect(recovered.local.pending, target.pending);
      cloud.offline = false;
      await expectLater(sync.apply(recovered, upload: false), throwsStateError);
      expect(target.document.json['desktop'], {'font': 22});
      final refreshed = await sync.recoverReview(recovered);
      expect(refreshed.merge.resolve().json['desktop'], {'font': 22});
    },
  );
  test('review and cancellation are read-only; pull never publishes', () async {
    final cloud = Cloud()
      ..current = ConfigurationRevision(revision: 1, document: doc(16));
    final target = Target();
    final sync = ConfigurationSyncService(cloud: cloud, target: target);
    final review = await sync.review();
    expect(target.document.json['desktop'], {'font': 12});
    expect(target.base, isNull);
    review.merge.chooseAll(.remote);
    await sync.apply(review, upload: false);
    expect(target.document.json['desktop'], {'font': 16});
    expect(cloud.writes, 0);
    expect(target.backup!.json['desktop'], {'font': 12});
  });
  test('lost publication response can retry without duplicate revision or losing later local edits', () async {
    final cloud = Cloud()..loseResponse = true;
    final target = Target();
    final sync = ConfigurationSyncService(cloud: cloud, target: target);
    final review = await sync.review();
    await expectLater(sync.apply(review, upload: true), throwsStateError);
    expect(target.pending, isNotNull);
    target.document = doc(20);
    await sync.retryPending();
    expect(cloud.writes, 1);
    expect(target.pending, isNull);
    expect(target.document.json['desktop'], {'font': 20});
    expect(target.base!.document.json['desktop'], {'font': 12});
  });
  test(
    'remote and local races invalidate an already prepared review',
    () async {
      final cloud = Cloud();
      final target = Target();
      final sync = ConfigurationSyncService(cloud: cloud, target: target);
      final review = await sync.review();
      cloud.current = ConfigurationRevision(revision: 1, document: doc(18));
      await expectLater(sync.apply(review, upload: true), throwsStateError);
      expect(target.backup, isNull);
      cloud.current = null;
      target.document = doc(14);
      await expectLater(sync.apply(review, upload: false), throwsStateError);
      expect(target.backup, isNull);
    },
  );

  test(
    'private preference sync preserves local commands, prompts and URLs',
    () async {
      final target = Target()
        ..document = ConfigurationDocument.empty().withBlocks({
          'desktop': {
            'settings': {
              'terminal': {'fontSize': 12, 'fontFamily': 'local font'},
              'aiTextGeneration': {'customCommand': 'fixture local command'},
              'aiDictation': {'remoteBaseUrl': 'https://local.example.test'},
              'futureSection': {'futureField': 'local'},
            },
          },
          'shared': {
            'agentProfiles': {
              'items': {
                'fixture': {'command': 'local command'},
              },
            },
          },
          'mobile': {
            'dictation': {
              'language': 'en',
              'providerBaseUrl': 'https://local.example.test',
            },
          },
        });
      final original = target.document;
      final cloud = Cloud()
        ..current = ConfigurationRevision(
          revision: 1,
          document: ConfigurationDocument.empty().withBlocks({
            'desktop': {
              'settings': {
                'terminal': {'fontSize': 18},
              },
            },
            'mobile': {
              'dictation': {'language': 'ja'},
            },
          }),
        );
      final sync = ConfigurationSyncService(
        cloud: cloud,
        target: target,
        preferencesOnly: true,
        privateOrigin: 'https://private.example.test',
      );
      final review = await sync.review();
      review.merge.chooseAll(.remote);
      await sync.apply(review, upload: true);
      final remote = cloud.current!.document;
      expect(remote.json['shared'], isEmpty);
      expect(jsonMap(jsonMap(remote.json['desktop'])['settings']), {
        'terminal': {'fontSize': 18},
      });
      expect(remote.json['mobile'], {
        'dictation': {'language': 'ja'},
      });
      expect(target.document.json['shared'], original.json['shared']);
      expect(target.document.json['mobile'], original.json['mobile']);
      final settings = jsonMap(
        jsonMap(target.document.json['desktop'])['settings'],
      );
      expect(settings['terminal'], {
        'fontSize': 18,
        'fontFamily': 'local font',
      });
      expect(settings['aiTextGeneration'], {
        'customCommand': 'fixture local command',
      });
      expect(settings['aiDictation'], {
        'remoteBaseUrl': 'https://local.example.test',
      });
      expect(settings['futureSection'], {'futureField': 'local'});
    },
  );

  test(
    'private sync refuses broad remote snapshots and legacy unsafe retries',
    () async {
      final unsafe = ConfigurationDocument.empty().withBlocks({
        'desktop': {
          'settings': {
            'aiTextGeneration': {'customCommand': 'fixture command'},
          },
        },
      });
      final cloud = Cloud()
        ..current = ConfigurationRevision(revision: 1, document: unsafe);
      final target = Target()
        ..pending = {
          'operationId': 'legacy',
          'document': unsafe.json,
          '_privateOrigin': 'https://private.example.test',
        };
      final sync = ConfigurationSyncService(
        cloud: cloud,
        target: target,
        preferencesOnly: true,
        privateOrigin: 'https://private.example.test',
      );
      await expectLater(sync.review(), throwsStateError);
      await expectLater(sync.retryPending(), throwsStateError);
      expect(cloud.writes, 0);
      expect(target.backup, isNull);
    },
  );

  test('private pending upload is scoped to the reviewed server', () async {
    final cloud = Cloud()..loseResponse = true;
    final target = Target()
      ..document = ConfigurationDocument.empty().withBlocks({
        'desktop': {
          'settings': {
            'terminal': {'fontSize': 12},
          },
        },
      });
    final original = ConfigurationSyncService(
      cloud: cloud,
      target: target,
      preferencesOnly: true,
      privateOrigin: 'https://private.example.test',
    );
    final review = await original.review();
    await expectLater(original.apply(review, upload: true), throwsStateError);
    expect(target.pending!['_privateOrigin'], 'https://private.example.test');
    final other = Cloud();
    final switched = ConfigurationSyncService(
      cloud: other,
      target: target,
      preferencesOnly: true,
      privateOrigin: 'https://other.example.test',
    );
    await expectLater(switched.retryPending(), throwsStateError);
    expect(other.writes, 0);
    await original.retryPending();
    expect(cloud.writes, 1);
    expect(target.pending, isNull);
  });

  test(
    'private review cannot be applied through another server or account',
    () async {
      final target = Target()
        ..document = ConfigurationDocument.empty().withBlocks({
          'desktop': {
            'settings': {
              'terminal': {'fontSize': 16},
            },
          },
        });
      final original = ConfigurationSyncService(
        cloud: Cloud(),
        target: target,
        preferencesOnly: true,
        privateOrigin: 'https://private.example.test',
      );
      final review = await original.review();
      final other = Cloud();
      final switched = ConfigurationSyncService(
        cloud: other,
        target: target,
        preferencesOnly: true,
        privateOrigin: 'https://other.example.test',
      );
      await expectLater(switched.apply(review, upload: true), throwsStateError);
      await expectLater(
        switched.apply(review, upload: false),
        throwsStateError,
      );
      expect(other.writes, 0);
      expect(target.backup, isNull);
    },
  );

  test('private numeric preferences obey desktop limits and preserve local invalid values', () {
    for (final (section, key, value) in [
      ('terminal', 'fontSize', 0),
      ('terminal', 'fontSize', 49),
      ('terminal', 'lineHeight', 0.5),
      ('terminal', 'backgroundOpacity', 2),
      ('terminal', 'tuiScrollSensitivity', 11),
      ('editor', 'tabSize', 0),
      ('editor', 'autosaveDelaySeconds', 61),
    ]) {
      final local = ConfigurationDocument.empty().withBlocks({
        'desktop': {
          'settings': {
            section: {key: value},
          },
        },
      });
      expect(() => requirePrivatePreferences(local), throwsStateError);
      final projected = privatePreferences(local);
      expect(projected.json['desktop'], isEmpty);
      final applied = applyPrivatePreferences(local, projected, {'desktop'});
      expect(applied.digest, local.digest);
    }
  });

  test('private historical restore never introduces excluded fields', () async {
    final cloud = Cloud()
      ..current = ConfigurationRevision(
        revision: 2,
        document: ConfigurationDocument.empty().withBlocks({
          'desktop': {
            'settings': {
              'terminal': {'fontSize': 20, 'cursorBlink': true},
            },
          },
        }),
      )
      ..historical = ConfigurationRevision(
        revision: 1,
        document: ConfigurationDocument.empty().withBlocks({
          'desktop': {
            'settings': {
              'terminal': {'fontSize': 12},
            },
          },
        }),
      );
    final target = Target()
      ..document = cloud.current!.document
      ..base = cloud.current;
    final sync = ConfigurationSyncService(
      cloud: cloud,
      target: target,
      preferencesOnly: true,
      privateOrigin: 'https://private.example.test',
    );
    final review = await sync.review(historicalRevision: 1);
    review.merge.chooseAll(.remote);
    await sync.apply(review, upload: true);
    expect(cloud.current!.document.json['desktop'], {
      'settings': {
        'terminal': {'fontSize': 12},
      },
    });
    requirePrivatePreferences(cloud.current!.document);
  });
}
