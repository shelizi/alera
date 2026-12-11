import 'dart:async';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_workspace_sidebar_client.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:flutter_test/flutter_test.dart';

class _Client with MobileRuntimeWorkspaceSidebarClient {
  _Client(this.record, {this.sections = true, this.readFails = false});

  final Map<String, Object?> record;
  final bool sections;
  final bool readFails;
  final failure = TimeoutException('update response lost');
  final requests = <String>[];
  Map<String, Object?>? submitted;

  @override
  Set<String> get runtimeCapabilities => {if (sections) 'workspaceSectionsV1'};

  @override
  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async {
    requests.add(type);
    if (type == 'workbenchViewPrefs.update') {
      submitted = payload;
      throw failure;
    }
    if (type == 'workbenchViewPrefs.get') {
      if (readFails) throw StateError('recovery read failed');
      return record;
    }
    throw StateError('Unexpected request: $type');
  }

  @override
  Future<Object?> request(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async => throw StateError('Unexpected request: $type');

  @override
  Future<List<Object?>> requestList(
    String type, [
    Map<String, Object?> payload = const {},
  ]) async => throw StateError('Unexpected request: $type');
}

Map<String, Object?> _record(MobileViewPrefs prefs, {int revision = 9}) => {
  'revision': revision,
  'prefs': prefs.toJson(),
};

void _expectOneWriteAndRead(_Client client, int revision) {
  expect(client.requests, [
    'workbenchViewPrefs.update',
    'workbenchViewPrefs.get',
  ]);
  expect(client.submitted?['expectedRevision'], revision);
}

void main() {
  const defaults = MobileViewPrefs(revision: 8);
  const ordered = MobileViewPrefs(
    revision: 8,
    selectedProjectIds: {'alpha', 'beta'},
    supportsManualOrder: true,
    projectOrder: ['alpha', 'beta'],
    workspaceOrder: ['one', 'two'],
  );

  test(
    'new revision confirms explicit fields with unordered selections',
    () async {
      final record = _record(ordered);
      (record['prefs'] as Map)['selectedProjectIds'] = ['beta', 'alpha'];
      final client = _Client(record);
      final saved = await client.updateWorkbenchViewPrefs(ordered);
      expect(saved.revision, 9);
      expect(saved.selectedProjectIds, ordered.selectedProjectIds);
      expect(saved.projectOrder, ordered.projectOrder);
      _expectOneWriteAndRead(client, 8);
    },
  );

  for (final (label, mutate) in <(String, void Function(Map<String, Object?>))>[
    ('stale revision', (record) => record['revision'] = 8),
    ('older revision', (record) => record['revision'] = 7),
    ('missing revision', (record) => record.remove('revision')),
    ('malformed revision', (record) => record['revision'] = '9'),
    ('missing preferences', (record) => record.remove('prefs')),
    ('empty preferences', (record) => record['prefs'] = <String, Object?>{}),
    (
      'omitted default field',
      (record) => (record['prefs'] as Map).remove('groupBy'),
    ),
    (
      'unknown enum',
      (record) => (record['prefs'] as Map)['groupBy'] = 'future',
    ),
    (
      'invalid boolean',
      (record) => (record['prefs'] as Map)['showActiveWorkspacesOnly'] = 0,
    ),
    (
      'invalid empty selection',
      (record) => (record['prefs'] as Map)['selectedTagIds'] = [42],
    ),
  ]) {
    test('timeout remains unconfirmed for $label', () async {
      final record = _record(defaults);
      mutate(record);
      final client = _Client(record);
      await expectLater(
        client.updateWorkbenchViewPrefs(defaults),
        throwsA(same(client.failure)),
      );
      _expectOneWriteAndRead(client, 8);
    });
  }

  test('duplicate selection cannot stand in for a missing member', () async {
    final record = _record(ordered);
    (record['prefs'] as Map)['selectedProjectIds'] = ['alpha', 'alpha'];
    final client = _Client(record);
    await expectLater(
      client.updateWorkbenchViewPrefs(ordered),
      throwsA(same(client.failure)),
    );
    _expectOneWriteAndRead(client, 8);
  });

  test('manual order must match rather than just membership', () async {
    final record = _record(ordered);
    (record['prefs'] as Map)['workspaceOrder'] = ['two', 'one'];
    final client = _Client(record);
    await expectLater(
      client.updateWorkbenchViewPrefs(ordered),
      throwsA(same(client.failure)),
    );
    _expectOneWriteAndRead(client, 8);
  });

  test('legacy Host only needs to confirm fields actually submitted', () async {
    final desired = defaults.copyWith(groupBy: MobileWorkspaceGroupBy.section);
    final record = _record(defaults);
    (record['prefs'] as Map)
      ..remove('sectionSort')
      ..remove('collapsedSectionIds')
      ..remove('othersSectionCollapsed');
    final client = _Client(record, sections: false);
    final saved = await client.updateWorkbenchViewPrefs(desired);
    expect(saved.groupBy, MobileWorkspaceGroupBy.project);
    expect(saved.revision, 9);
    expect(client.submitted?['prefs'], record['prefs']);
    _expectOneWriteAndRead(client, 8);
  });

  test(
    'failed recovery read preserves original timeout without retry',
    () async {
      final client = _Client(_record(defaults), readFails: true);
      await expectLater(
        client.updateWorkbenchViewPrefs(defaults),
        throwsA(same(client.failure)),
      );
      _expectOneWriteAndRead(client, 8);
    },
  );
}
