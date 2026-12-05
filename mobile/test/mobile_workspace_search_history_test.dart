import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_search_history.dart';
import 'package:alera_mobile/src/features/workbench/infra/local_workspace_search_history_repository.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

MobileWorkspaceSearchRecipe recipe(String query, {bool matchCase = false}) =>
    MobileWorkspaceSearchRecipe(query: query, caseSensitive: matchCase);

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('MRU is exact and bounded; favorites are independent', () {
    var history = MobileWorkspaceSearchHistory();
    for (var n = 0; n < 24; n++) {
      history = history.record(recipe('query $n'));
    }
    expect(history.recent.length, 20);
    expect(history.recent.first.query, 'query 23');
    expect(history.recent.last.query, 'query 4');
    history = history.record(recipe('query 10')).record(recipe('query 10'));
    expect(history.recent.first.query, 'query 10');
    expect(history.recent.where((item) => item.query == 'query 10').length, 1);
    history = history.record(recipe('query 10', matchCase: true));
    expect(history.recent.where((item) => item.query == 'query 10').length, 2);
    const advanced = MobileWorkspaceSearchRecipe(
      query: r'token\d+',
      caseSensitive: true,
      options: MobileWorkspaceContentSearchOptions(
        regex: true,
        wholeWord: true,
        include: '*.rs',
        exclude: 'generated/**',
      ),
    );
    history = history.saveFavorite(advanced).saveFavorite(advanced);
    expect(history.favorites.length, 1);
    history = history.clearRecent();
    expect(history.recent, isEmpty);
    expect(history.favorites.single.sameAs(advanced), isTrue);
    for (var n = 0; n < 20; n++) {
      history = history.saveFavorite(recipe('favorite $n'));
    }
    expect(history.favorites.length, 12);
    expect(history.isFavorite(advanced), isTrue);
    final restored = MobileWorkspaceSearchHistory.fromJson(
      jsonDecode(jsonEncode(history.toJson())),
    );
    expect(restored.toJson(), history.toJson());
    expect(restored.removeFavorite(advanced).isFavorite(advanced), isFalse);
  });

  test('invalid saved recipes are rejected rather than silently changed', () {
    final valid = recipe(' valid  ');
    final decoded = MobileWorkspaceSearchHistory.fromJson({
      'version': 1,
      'recent': [
        valid.toJson(),
        valid.toJson(),
        {...valid.toJson(), 'query': ''},
        {...valid.toJson(), 'query': 'bad\nquery'},
        {...valid.toJson(), 'query': 'x' * 257},
        {...valid.toJson(), 'caseSensitive': 'true'},
        {
          ...valid.toJson(),
          'options': {'regex': true},
        },
        {
          ...valid.toJson(),
          'options': {...valid.options.toJson(), 'include': 'x' * 1025},
        },
      ],
      'favorites': 'invalid',
    });
    expect(decoded.recent.single.query, ' valid  ');
    expect(decoded.favorites, isEmpty);
    expect(
      MobileWorkspaceSearchHistory.fromJson({'version': 99}).recent,
      isEmpty,
    );
  });

  test(
    'secure store persists and serializes across instances and scopes',
    () async {
      FlutterSecureStorage.setMockInitialValues({});
      final first = LocalWorkspaceSearchHistoryRepository(
        hostId: 'host-a',
        workspaceId: 'ws',
      );
      final second = LocalWorkspaceSearchHistoryRepository(
        hostId: 'host-a',
        workspaceId: 'ws',
      );
      final otherHost = LocalWorkspaceSearchHistoryRepository(
        hostId: 'host-b',
        workspaceId: 'ws',
      );
      final otherWorkspace = LocalWorkspaceSearchHistoryRepository(
        hostId: 'host-a',
        workspaceId: 'ws2',
      );

      await Future.wait([
        first.update((history) => history.record(recipe('first'))),
        second.update((history) => history.record(recipe('second'))),
        first.update((history) => history.saveFavorite(recipe('favorite'))),
        otherHost.update((history) => history.record(recipe('other'))),
      ]);
      final saved = await second.load();
      expect(saved.recent.map((item) => item.query), ['second', 'first']);
      expect(saved.favorites.single.query, 'favorite');
      expect((await otherHost.load()).recent.single.query, 'other');
      expect((await otherWorkspace.load()).recent, isEmpty);
      await first.update((history) => history.clearRecent());
      expect((await second.load()).favorites.single.query, 'favorite');
      await second.update((_) => MobileWorkspaceSearchHistory());
      expect((await first.load()).favorites, isEmpty);
      final raw = await const FlutterSecureStorage().readAll();
      expect(raw.length, 1);
      expect(
        raw.keys.single.startsWith('alera.mobile.workspaceSearch.v1.'),
        isTrue,
      );
      expect(raw.keys.single.contains('host-b'), isFalse);
      expect(raw.keys.single.contains('ws'), isFalse);
      expect((await otherHost.load()).recent.single.query, 'other');
    },
  );

  test('corrupt secure data and failed mutation do not poison subsequent operations', () async {
    FlutterSecureStorage.setMockInitialValues({});
    final repository = LocalWorkspaceSearchHistoryRepository(
      hostId: 'h',
      workspaceId: 'w',
    );
    await repository.update((history) => history.record(recipe('first')));
    final storage = const FlutterSecureStorage();
    final keys = await storage.readAll();
    await storage.write(key: keys.keys.single, value: '{invalid');
    expect((await repository.load()).recent, isEmpty);
    await expectLater(
      repository.update((_) => throw StateError('write failed')),
      throwsStateError,
    );
    await repository.update((history) => history.record(recipe('second')));
    expect((await repository.load()).recent.single.query, 'second');
  });
}
