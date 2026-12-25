import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/workspace_content_search.dart';
import 'package:flutter_test/flutter_test.dart';

MobileWorkspaceContentHit _hit(int line) => .new(
  relativePath: 'a.txt',
  line: line,
  column: 1,
  matched: 'x',
  before: '',
  after: '',
  textSha256: 'a' * 64,
);

class _FakeClient(final List<int> pages)
    extends Fake
    implements MobileWorkspaceContentCursorClient {
  int cancelled = 0;
  bool _open = false;

  @override
  Future<MobileWorkspaceContentCursorSession> startWorkspaceContentCursor({
    required String workspaceId,
    required String query,
    bool caseSensitive = false,
  }) async {
    // As the Host does.
    if (_open) throw StateError('Close an existing workspace search');
    _open = true;
    return .new(id: 'search', workspaceId: workspaceId);
  }

  @override
  Future<MobileWorkspaceContentCursorPage> nextWorkspaceContentCursor(
    MobileWorkspaceContentCursorSession session,
    int page,
  ) async => .new(
    result: .new(
      items: [for (var i = 0; i < pages[page]; i++) _hit(page * 100 + i + 1)],
      scannedFiles: 1,
      skippedFiles: 0,
      limited: false,
    ),
    totalMatches: 100,
    done: page == pages.length - 1,
  );

  @override
  Future<void> cancelWorkspaceContentCursor(
    MobileWorkspaceContentCursorSession session,
  ) async {
    await Future<void>.delayed(const Duration(milliseconds: 5));
    _open = false;
    cancelled++;
  }
}

void main() {
  Stream<ContentSearchMatches> search(_FakeClient client) =>
      searchWorkspaceContents(
        client,
        'workspace',
        'x',
        caseSensitive: false,
        limit: 5,
      );

  test('collects every page and tells when the Host is done', () async {
    final client = _FakeClient([2, 0, 1]);
    final states = await search(client).toList();
    expect([for (final state in states) state.hits.length], [0, 0, 2, 2, 3]);
    expect(states.where((state) => !state.searching), [states.last]);
    expect(states.last.limited, isFalse);
    expect(client.cancelled, 1);
  });

  test('stops the Host once enough lines were found', () async {
    final client = _FakeClient([4, 4, 4]);
    final last = await search(client).last;
    expect(last.hits.length, 5);
    expect((last.searching, last.limited), (false, true));
    expect(client.cancelled, 1);
  });

  test('stops the Host when nobody is looking any more', () async {
    final client = _FakeClient([1, 1, 1]);
    await search(client).firstWhere((state) => state.hits.isNotEmpty);
    expect(client.cancelled, 1);
  });

  test('a new query waits until the Host closed the previous one', () async {
    final client = _FakeClient([1, 1, 1]);
    for (var typed = 0; typed < 3; typed++) {
      unawaited(search(client).listen((_) {}).cancel());
      final abandoned = search(client).listen((_) {});
      await Future<void>.delayed(const Duration(milliseconds: 1));
      unawaited(abandoned.cancel());
    }
    expect((await search(client).last).hits.length, 3);
    expect((await search(client).last).hits.length, 3);
  });
}
