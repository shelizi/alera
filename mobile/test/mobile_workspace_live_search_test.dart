import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_content_search_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

class _Source implements MobileRuntimeClient {
  final changes = StreamController<MobileRuntimeEvent>.broadcast();
  late Future<MobileWorkspaceQuickOpenSession> Function() refresh;
  final previous = <String?>[];

  @override
  Future<MobileWorkspaceQuickOpenSession> startWorkspaceQuickOpen(
    String workspaceId, {
    String? cwd,
    String? previousSessionId,
  }) {
    previous.add(previousSessionId);
    return refresh();
  }

  @override
  Stream<MobileRuntimeEvent> get events => changes.stream;

  @override
  bool get supportsWorkspaceWatch => false;

  void changed(String workspace, {int count = 1, bool? filenamesChanged}) {
    for (var i = 0; i < count; i++) {
      changes.add(
        MobileRuntimeEvent('workspaceFilesChanged', {
          'workspaceId': workspace,
          'filenamesChanged': ?filenamesChanged,
        }),
      );
    }
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Cursor implements MobileWorkspaceContentCursorClient {
  final starts = <(String, String)>[];
  final pages = <(String, int)>[];
  final replies = <Completer<MobileWorkspaceContentCursorPage>>[];
  final closed = <String>[];

  @override
  bool get supportsWorkspaceContentCursor => true;

  @override
  Future<MobileWorkspaceContentCursorSession> startWorkspaceContentCursor({
    required String workspaceId,
    required String query,
    bool caseSensitive = false,
  }) async {
    starts.add((workspaceId, query));
    return MobileWorkspaceContentCursorSession(
      id: 'cursor-${starts.length}',
      workspaceId: workspaceId,
    );
  }

  @override
  Future<MobileWorkspaceContentCursorPage> nextWorkspaceContentCursor(
    MobileWorkspaceContentCursorSession session,
    int page,
  ) {
    pages.add((session.id, page));
    final reply = Completer<MobileWorkspaceContentCursorPage>();
    replies.add(reply);
    return reply.future;
  }

  @override
  Future<void> cancelWorkspaceContentCursor(
    MobileWorkspaceContentCursorSession session,
  ) async {
    closed.add(session.id);
  }
}

MobileWorkspaceContentCursorPage _page(
  List<int> lines,
  int total, {
  bool done = false,
  int scanned = 1,
}) => MobileWorkspaceContentCursorPage(
  result: MobileWorkspaceContentSearchResult(
    items: lines
        .map(
          (line) => MobileWorkspaceContentHit(
            relativePath: 'main.rs',
            line: line,
            column: 1,
            matched: 'needle',
            before: '',
            after: '',
            textSha256: 'a' * 64,
          ),
        )
        .toList(),
    scannedFiles: scanned,
    skippedFiles: 0,
    limited: false,
  ),
  totalMatches: total,
  done: done,
);

Future<void> _event(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 120));
  await tester.pump();
  await tester.pump();
}

Finder _line(int line) => find.text('Line $line · Column 1');

void main() {
  testWidgets(
    'full-text refresh retains old pages, coalesces trailing events and disables stale replacement',
    (tester) async {
      final source = _Source();
      final cursor = _Cursor();
      addTearDown(source.changes.close);
      await tester.pumpWidget(
        MaterialApp(
          home: WorkspaceContentSearchScreen(
            workspaceId: 'ws',
            cursorClient: cursor,
            changeSource: source,
            search: (_, _) async =>
                throw StateError('Legacy search must not run'),
            openHit: (_) async {},
            quickOpen: () async {},
            readForReplace: (_) async =>
                throw StateError('Stale replacements must not open'),
          ),
        ),
      );
      await tester.enterText(find.byType(TextField).first, 'needle');
      await tester.pump();
      await tester.tap(find.byTooltip('Search workspace'));
      await tester.pump();
      cursor.replies.single.complete(_page([1, 2], 2));
      await tester.pumpAndSettle();
      expect(_line(1), findsOneWidget);
      source.changed('another', count: 1000);
      await _event(tester);
      expect(cursor.starts.length, 1);
      source.changed('ws', count: 1000);
      await _event(tester);
      expect(cursor.starts.length, 2);
      expect(cursor.closed, contains('cursor-1'));
      expect(_line(1), findsOneWidget);
      expect(
        tester
            .widget<IconButton>(
              find.byWidgetPredicate(
                (w) => w is IconButton && w.tooltip == 'Preview replacements',
              ),
            )
            .onPressed,
        isNull,
      );
      cursor.replies[1].complete(_page([3], 1));
      await tester.pump();
      expect(cursor.pages.last, ('cursor-2', 1));
      expect(_line(1), findsOneWidget);
      expect(_line(3), findsNothing);
      source.changed('ws', count: 1000);
      await _event(tester);
      expect(cursor.starts.length, 2);
      cursor.replies[2].complete(_page([4], 2, done: true, scanned: 2));
      await tester.pump();
      await tester.pump();
      await tester.pump();
      expect(cursor.starts.length, 3);
      cursor.replies[3].complete(_page([5], 1, done: true));
      await tester.pumpAndSettle();
      expect(_line(1), findsNothing);
      expect(_line(3), findsNothing);
      expect(_line(5), findsOneWidget);
      expect(
        tester
            .widget<IconButton>(
              find.byWidgetPredicate(
                (w) => w is IconButton && w.tooltip == 'Preview replacements',
              ),
            )
            .onPressed,
        isNotNull,
      );
      source.changed('ws');
      await _event(tester);
      expect(cursor.starts.length, 4);
      cursor.replies[4].completeError(StateError('network failure'));
      await tester.pumpAndSettle();
      expect(_line(5), findsOneWidget);
      expect(
        tester
            .widget<IconButton>(
              find.byWidgetPredicate(
                (w) => w is IconButton && w.tooltip == 'Preview replacements',
              ),
            )
            .onPressed,
        isNull,
      );
      expect(cursor.closed, contains('cursor-4'));
      await tester.enterText(find.byType(TextField).first, 'other');
      await tester.pump();
      source.changed('ws');
      await _event(tester);
      expect(cursor.starts.length, 4);
      expect(_line(5), findsNothing);
      await tester.tap(find.byTooltip('Search workspace'));
      await tester.pump();
      cursor.replies[5].complete(_page([6], 1));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Cancel workspace search'));
      await tester.pumpAndSettle();
      source.changed('ws');
      await _event(tester);
      expect(cursor.starts.length, 5);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'Quick Open retains read-only matches, uses the latest query and releases superseded indexes',
    (tester) async {
      final source = _Source();
      addTearDown(source.changes.close);
      final starts = <Completer<MobileWorkspaceQuickOpenSession>>[];
      source.refresh = () {
        final pending = Completer<MobileWorkspaceQuickOpenSession>();
        starts.add(pending);
        return pending.future;
      };
      final searches = <(String, String)>[];
      final replies = <Completer<List<MobileWorkspaceQuickOpenMatch>>>[];
      final stopped = <String>[];
      MobileWorkspaceQuickOpenSession session(int n) =>
          MobileWorkspaceQuickOpenSession(id: 'index-$n', indexedFileCount: 5);
      List<MobileWorkspaceQuickOpenMatch> matches(String path) => [
        MobileWorkspaceQuickOpenMatch(relativePath: path, score: 1),
      ];
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: WorkspaceFilePickerSheet(
              workspaceId: 'ws',
              watchClient: source,
              start: () {
                final pending = Completer<MobileWorkspaceQuickOpenSession>();
                starts.add(pending);
                return pending.future;
              },
              search: (session, query) {
                searches.add((session.id, query));
                final reply = Completer<List<MobileWorkspaceQuickOpenMatch>>();
                replies.add(reply);
                return reply.future;
              },
              stop: (session) async {
                stopped.add(session.id);
              },
            ),
          ),
        ),
      );
      starts[0].complete(session(1));
      await tester.pump();
      replies[0].complete(matches('old.dart'));
      await tester.pumpAndSettle();
      final old = find.byKey(const ValueKey('old.dart'));
      expect(old, findsOneWidget);
      source.changed('ws', count: 1000, filenamesChanged: false);
      await _event(tester);
      expect(starts.length, 1);
      expect(stopped, isEmpty);
      source.changed('other');
      await _event(tester);
      expect(starts.length, 1);
      source.changed('ws', count: 1000);
      await _event(tester);
      expect(starts.length, 2);
      expect(stopped, isEmpty);
      expect(source.previous, ['index-1']);
      expect(old, findsOneWidget);
      expect(tester.widget<ListTile>(old).onTap, isNull);
      source.changed('ws', count: 1000);
      await _event(tester);
      expect(starts.length, 2);
      await tester.enterText(find.byType(TextField), 'latest');
      await tester.pump();
      expect(old, findsNothing);
      starts[1].complete(session(2));
      await tester.pump();
      expect(searches.last, ('index-2', 'latest'));
      replies[1].complete(matches('intermediate.dart'));
      await tester.pump();
      await tester.pump();
      expect(starts.length, 3);
      expect(stopped, ['index-1']);
      expect(source.previous, ['index-1', 'index-2']);
      starts[2].complete(session(3));
      await tester.pump();
      expect(stopped, ['index-1', 'index-2']);
      expect(searches.last, ('index-3', 'latest'));
      replies[2].complete(matches('latest.dart'));
      await tester.pumpAndSettle();
      final latest = find.byKey(const ValueKey('latest.dart'));
      expect(latest, findsOneWidget);
      expect(tester.widget<ListTile>(latest).onTap, isNotNull);
      source.changed('ws');
      await _event(tester);
      starts[3].completeError(StateError('offline'));
      await tester.pumpAndSettle();
      expect(latest, findsOneWidget);
      expect(tester.widget<ListTile>(latest).onTap, isNull);
      await tester.tap(find.text('Retry'));
      await tester.pump();
      expect(starts.length, 5);
      await tester.pumpWidget(const SizedBox.shrink());
      starts[4].complete(session(5));
      await tester.pump();
      expect(stopped, contains('index-5'));
      source.changed('ws');
      await _event(tester);
      expect(starts.length, 5);
    },
  );
}
