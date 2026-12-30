import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename_search_state.dart';
import 'package:flutter_test/flutter_test.dart';

const _delay = Duration(milliseconds: 180);

MobileWorkspaceDirectoryEntry _file(String path) =>
    MobileWorkspaceDirectoryEntry(
      name: path.split('/').last,
      relativePath: path,
      isDirectory: false,
      sizeBytes: 5,
    );

class _Client implements MobileWorkspaceFilenameCursorClient {
  _Client({this.cursor = false, this.refresh = false});

  final bool cursor;
  final bool refresh;
  final calls = <String>[];
  bool more = false;
  bool fail = false;
  Completer<void>? gate;

  @override
  bool get supportsWorkspaceFilenameCursor => cursor;
  @override
  bool get supportsWorkspaceFilenameRefresh => refresh;

  MobileWorkspaceFilenameCursorPage _page(
    String query,
    bool showHidden,
    int page,
  ) => MobileWorkspaceFilenameCursorPage(
    sessionId: 'session',
    workspaceId: 'ws',
    query: query,
    showHidden: showHidden,
    page: page,
    hasMore: more,
    scannedDirectories: page + 1,
    scannedEntries: 100,
    items: [_file('src/$query-$page.txt')],
  );

  @override
  Future<MobileWorkspaceFilenameCursorPage> startWorkspaceFilenameCursor({
    required String workspaceId,
    required String query,
    required bool showHidden,
    bool fresh = false,
  }) async {
    calls.add('start:$workspaceId:$query:$showHidden:$fresh');
    await gate?.future;
    if (fail) throw StateError('Host search failed');
    return _page(query, showHidden, 0);
  }

  @override
  Future<MobileWorkspaceFilenameCursorPage> nextWorkspaceFilenameCursor(
    MobileWorkspaceFilenameCursorPage previous,
  ) async {
    calls.add('next:${previous.page + 1}');
    return _page(previous.query, previous.showHidden, previous.page + 1);
  }

  @override
  Future<void> cancelWorkspaceFilenameCursor(String sessionId) async {
    calls.add('cancel:$sessionId');
  }

  Future<MobileWorkspaceDirectoryPage> readFolder(
    String directory,
    int offset,
    int limit,
  ) async {
    calls.add('folder:$directory');
    return MobileWorkspaceDirectoryPage(
      items: [_file('needle.txt'), _file('other.txt')],
      nextOffset: 2,
      hasMore: false,
    );
  }
}

void main() {
  late MobileWorkspaceFilenameCache cache;
  late MobileFilenameScope scope;
  late MobileWorkspaceFilenameSearchState search;

  setUp(() {
    cache = MobileWorkspaceFilenameCache(now: () => Duration.zero);
    scope = ('host', 'ws', false);
    search = MobileWorkspaceFilenameSearchState(
      cache: cache,
      scope: () => scope,
    );
  });
  tearDown(() => search.dispose());

  void remember(Object source, String path) =>
      cache.session(scope, source).record('', [_file(path)]);

  Future<MobileFilenameSearchBatch> next(
    _Client client, {
    bool fresh = false,
    bool Function()? isCurrent,
  }) => search.next(
    client: client,
    readFolder: client.readFolder,
    fresh: fresh,
    isCurrent: isCurrent ?? () => true,
  );

  testWidgets('only the last typed query is sent, after the typing delay', (
    tester,
  ) async {
    final ready = <String>[];
    void type(String query) => search.change(
      query,
      source: null,
      onReady: () => ready.add(search.query),
    );

    type('ne');
    await tester.pump(const Duration(milliseconds: 170));
    type('needle');
    await tester.pump(const Duration(milliseconds: 170));
    expect(search.active, isTrue);
    expect(search.pending, isTrue);
    expect(ready, isEmpty);

    await tester.pump(const Duration(milliseconds: 10));
    expect(search.pending, isFalse);
    expect(ready, ['needle']);
  });

  testWidgets('empty, invalid, cleared and disposed searches never start', (
    tester,
  ) async {
    var ready = 0;
    void type(String query) =>
        search.change(query, source: null, onReady: () => ready++);

    type('src/needle');
    await tester.pump(_delay);
    expect(search.valid, isFalse);
    expect(search.pending, isTrue);

    type('needle');
    type('');
    await tester.pump(_delay);
    expect(search.active, isFalse);
    expect(search.valid, isTrue);
    expect(search.pending, isFalse);

    type('needle');
    search.clear();
    await tester.pump(_delay);
    expect(search.query, isEmpty);
    expect(search.pending, isFalse);

    type('needle');
    search.dispose();
    await tester.pump(_delay);
    expect(ready, 0);
  });

  test('a query is limited by bytes and by what a filename may contain', () {
    bool valid(String query) =>
        MobileWorkspaceFilenameSearchState.isValidQuery(query);
    expect(valid('a' * 256), isTrue);
    expect(valid('a' * 257), isFalse);
    expect(valid('檔' * 85), isTrue);
    expect(valid('檔' * 86), isFalse);
    expect(valid(r'a\b'), isFalse);
    expect(valid('a\nb'), isFalse);
  });

  test('hints belong to one Host, workspace and hidden setting', () {
    final source = Object();
    remember(source, 'needle.txt');
    void type(Object? from) {
      search.clear();
      search.change('needle', source: from, onReady: () {});
    }

    type(source);
    expect(search.preview.single.relativePath, 'needle.txt');
    type(Object());
    expect(search.preview, isEmpty);
    type(null);
    expect(search.preview, isEmpty);
    scope = ('host', 'ws', true);
    type(source);
    expect(search.preview, isEmpty);
    scope = ('host', 'other', false);
    type(source);
    expect(search.preview, isEmpty);
  });

  test('hints end with a result or a final answer, and with the cache', () {
    final source = Object();
    remember(source, 'needle.txt');
    search.change('needle', source: source, onReady: () {});

    search.settle(hasResults: false, hasMore: true);
    expect(search.preview, isNotEmpty);
    search.settle(hasResults: true, hasMore: true);
    expect(search.preview, isEmpty);

    search.restart(source: source, fresh: false);
    expect(search.preview, isNotEmpty);
    search.settle(hasResults: false, hasMore: false);
    expect(search.preview, isEmpty);

    search.restart(source: source, fresh: true);
    expect(search.preview, isEmpty);

    search.restart(source: source, fresh: false);
    search.invalidateCache();
    expect(search.preview, isEmpty);
    search.restart(source: source, fresh: false);
    expect(search.preview, isEmpty);
  });

  test('a page in progress ends with the page or with a new query', () {
    search.startPage();
    expect(search.pageLoading, isTrue);
    search.finishPage();
    expect(search.pageLoading, isFalse);

    search.startPage();
    search.restart(source: null, fresh: false);
    expect(search.pageLoading, isFalse);

    search.startPage();
    search.change('needle', source: null, onReady: () {});
    expect(search.pageLoading, isFalse);
  });

  test('a capable Host is asked by cursor and released when dropped', () async {
    final client = _Client(cursor: true)..more = true;
    scope = ('host', 'ws', true);
    search.change('needle', source: client, onReady: () {});

    final first = await next(client);
    expect(first.items.single.relativePath, 'src/needle-0.txt');
    expect(first.hasMore, isTrue);
    expect(search.hasMore, isTrue);
    final second = await next(client);
    expect(second.items.single.relativePath, 'src/needle-1.txt');

    search.drop();
    expect(search.hasMore, isFalse);
    await pumpEventQueue();
    expect(client.calls, [
      'start:ws:needle:true:false',
      'next:1',
      'cancel:session',
    ]);
  });

  test('a Host without a cursor is searched folder by folder', () async {
    final client = _Client();
    search.change('needle', source: client, onReady: () {});

    final batch = await next(client);
    expect(batch.items.single.relativePath, 'needle.txt');
    expect(batch.hasMore, isFalse);
    expect(client.calls, ['folder:']);
  });

  test('a refresh uses the cursor only when the Host can refresh', () async {
    final older = _Client(cursor: true);
    search.change('needle', source: older, onReady: () {});
    await next(older, fresh: true);
    expect(older.calls, ['folder:']);

    final newer = _Client(cursor: true, refresh: true);
    search.restart(source: newer, fresh: true);
    await next(newer, fresh: true);
    expect(newer.calls, ['start:ws:needle:false:true']);
  });

  test('results that arrive after a change of Host are not returned', () async {
    final gate = Completer<void>();
    final client = _Client(cursor: true)
      ..more = true
      ..gate = gate;
    search.change('needle', source: client, onReady: () {});
    var current = true;
    final pending = next(client, isCurrent: () => current);
    await pumpEventQueue();
    expect(client.calls, ['start:ws:needle:false:false']);
    current = false;
    gate.complete();

    expect((await pending).items, isEmpty);
    expect(client.calls.last, 'cancel:session');
  });

  test('a failed search reports the error and has no more results', () async {
    final client = _Client(cursor: true)..fail = true;
    search.change('needle', source: client, onReady: () {});

    await expectLater(next(client), throwsStateError);
    expect(search.hasMore, isFalse);
  });
}
