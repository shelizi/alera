import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'workspace_content_search.g.dart';

class const ContentSearchMatches({
  final List<MobileWorkspaceContentHit> hits = const [],
  final bool searching = true,

  /// More matches exist than are listed.
  final bool limited = false,
});

/// Lines that contain [query], delivered while the Host is still searching.
@Riverpod(retry: neverRetry)
Stream<ContentSearchMatches> workspaceContentSearch(
  Ref ref,
  String runtimeId,
  String workspaceId,
  String query, {
  required bool caseSensitive,
}) async* {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  yield* searchWorkspaceContents(
    client,
    workspaceId,
    query,
    caseSensitive: caseSensitive,
  );
}

/// When the last search of each connection was closed. The Host allows one per
/// connection and refuses the next until then.
final _closed = Expando<Future<void>>();

Stream<ContentSearchMatches> searchWorkspaceContents(
  MobileWorkspaceContentCursorClient client,
  String workspaceId,
  String query, {
  required bool caseSensitive,
  int limit = 500,
}) async* {
  final previous = _closed[client];
  final closed = Completer<void>();
  _closed[client] = closed.future;
  MobileWorkspaceContentCursorSession? open;
  try {
    await previous;
    // Every yield is also where a search that was given up ends.
    yield const ContentSearchMatches();
    final search = open = await client.startWorkspaceContentCursor(
      workspaceId: workspaceId,
      query: query,
      caseSensitive: caseSensitive,
    );
    var hits = const <MobileWorkspaceContentHit>[];
    for (var number = 0; ; number++) {
      yield ContentSearchMatches(hits: hits);
      final page = await client.nextWorkspaceContentCursor(search, number);
      final full = hits.length + page.result.items.length >= limit;
      hits = [...hits, ...page.result.items.take(limit - hits.length)];
      if (page.done || full) {
        yield ContentSearchMatches(
          hits: hits,
          searching: false,
          limited: page.result.limited || full,
        );
        return;
      }
    }
  } finally {
    try {
      if (open != null) await client.cancelWorkspaceContentCursor(open);
    } on Object {
      // The Host forgets the search when the connection ends.
    }
    closed.complete();
  }
}
