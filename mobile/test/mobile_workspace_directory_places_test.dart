import 'package:alera_mobile/src/features/workbench/infra/local_workspace_directory_places_repository.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  test('folder places have bounded independent favorites and MRU', () {
    var places = WorkspaceDirectoryPlaces();
    for (var i = 0; i < 30; i++) {
      places = places.visit('folder$i').toggleFavorite('folder$i');
    }
    expect(places.lastDirectory, 'folder29');
    expect(places.favorites, List.generate(20, (i) => 'folder$i'));
    expect(places.recent, List.generate(15, (i) => 'folder${29 - i}'));
    places = places.visit('folder19').visit('folder29');
    expect(places.recent.take(2), ['folder29', 'folder19']);
    expect(places.recent.toSet().length, 15);
    places = places.toggleFavorite('folder0').toggleFavorite('folder29');
    expect(places.favorites.length, 20);
    expect(places.favorites.last, 'folder29');
    places = places.clearRecent().visit('');
    expect(places.lastDirectory, '');
    expect(places.recent, isEmpty);
    expect(places.favorites.length, 20);
  });

  test('only portable relative directory names survive JSON decoding', () {
    const bad = ['../secret', '/abs', 'C:/Windows', 'foo//bar', 'foo/.git',
      'foo\\bar', 'NUL', 'foo/.alera-mobile-recovery-tmp', 'folder/..'];
    final places = WorkspaceDirectoryPlaces.fromJson({
      'version': 1, 'lastDirectory': '../escape',
      'favorites': [...bad, '', 'ok', 'ok', 'UPPER', 'upper', 4, 'a' * 256],
      'recent': [...bad, 'ok/child'],
    });
    expect(places.lastDirectory, '');
    expect(places.favorites, ['ok', 'UPPER', 'upper']);
    expect(places.recent, ['ok/child']);
    expect(validWorkspaceDirectoryPlace('資料/📁'), isTrue);
    expect(validWorkspaceDirectoryPlace('資料' * 50), isFalse);
    expect(places.visit('../bad'), same(places));
    expect(WorkspaceDirectoryPlaces.fromJson({'version': 2}).favorites, isEmpty);
  });

  test('secure storage isolates hosts and workspaces and serializes concurrent updates', () async {
    final first = LocalWorkspaceDirectoryPlacesRepository(hostId: 'host', workspaceId: 'work');
    final second = LocalWorkspaceDirectoryPlacesRepository(hostId: 'host', workspaceId: 'work');
    final otherHost = LocalWorkspaceDirectoryPlacesRepository(hostId: 'other', workspaceId: 'work');
    final otherWorkspace = LocalWorkspaceDirectoryPlacesRepository(hostId: 'host', workspaceId: 'other');
    await Future.wait([
      first.update((places) => places.visit('src')),
      second.update((places) => places.toggleFavorite('src')),
      first.update((places) => places.visit('src/deep')),
      second.update((places) => places.toggleFavorite('assets')),
    ]);
    final reopened = await LocalWorkspaceDirectoryPlacesRepository(
      hostId: 'host', workspaceId: 'work',
    ).load();
    expect(reopened.lastDirectory, 'src/deep');
    expect(reopened.recent, ['src/deep', 'src']);
    expect(reopened.favorites, ['src', 'assets']);
    expect((await otherHost.load()).favorites, isEmpty);
    expect((await otherWorkspace.load()).lastDirectory, '');
    await otherHost.update((places) => places.visit('secret'));
    final stored = await const FlutterSecureStorage().readAll();
    expect(stored.length, 2);
    expect(stored.keys.every((key) => RegExp(r'^alera\.mobile\.directoryPlaces\.v1\.[a-f0-9]{64}$').hasMatch(key)), isTrue);
    expect((await first.load()).lastDirectory, 'src/deep');
  });

  test('corrupt or oversized stored records fall back safely', () async {
    final repository = LocalWorkspaceDirectoryPlacesRepository(hostId: 'h', workspaceId: 'w');
    await repository.update((places) => places.visit('a'));
    const storage = FlutterSecureStorage();
    final key = (await storage.readAll()).keys.single;
    await storage.write(key: key, value: '{');
    expect((await repository.load()).lastDirectory, '');
    await storage.write(key: key, value: 'x' * (512 * 1024 + 1));
    expect((await repository.load()).recent, isEmpty);
    await repository.update((places) => places.visit('safe'));
    expect((await repository.load()).lastDirectory, 'safe');
  });

  test('last verified nested Git root persists independently and can be forgotten', () async {
    final repository = LocalWorkspaceDirectoryPlacesRepository(hostId: 'host', workspaceId: 'ws');
    final other = LocalWorkspaceDirectoryPlacesRepository(hostId: 'other', workspaceId: 'ws');
    final otherWorkspace = LocalWorkspaceDirectoryPlacesRepository(hostId: 'host', workspaceId: 'other');
    await repository.update((places) => places.selectNestedGitRoot('packages/inner'));
    await repository.update((places) => places.visit('src').toggleFavorite('src').clearRecent());
    final reopened = await LocalWorkspaceDirectoryPlacesRepository(hostId: 'host', workspaceId: 'ws').load();
    expect(reopened.lastNestedGitRoot, 'packages/inner');
    expect(reopened.lastDirectory, 'src');
    expect(reopened.favorites, ['src']);
    expect((await other.load()).lastNestedGitRoot, isNull);
    expect((await otherWorkspace.load()).lastNestedGitRoot, isNull);
    expect(reopened.selectNestedGitRoot('../bad'), same(reopened));
    expect(WorkspaceDirectoryPlaces.fromJson({'version': 1, 'lastNestedGitRoot': '/absolute'}).lastNestedGitRoot, isNull);
    expect(WorkspaceDirectoryPlaces.fromJson({'version': 1}).lastNestedGitRoot, isNull);
    await repository.update((places) => places.selectNestedGitRoot(null));
    expect((await repository.load()).lastNestedGitRoot, isNull);
  });
}
