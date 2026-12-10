import 'dart:async';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/terminal/domain/mobile_terminal_history_projection.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_history_viewport.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_history_window.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

const total = 4500;

MobileTerminalHistoryPage page(int start, int end) => MobileTerminalHistoryPage(
  start: start,
  end: end,
  totalRows: total,
  cols: 80,
  viewportRows: 24,
  alternateScreen: false,
  cursorX: 0,
  cursorY: 0,
  rows: List.generate(
    end - start,
    (i) => MobileTerminalHistoryRow(
      index: start + i,
      length: 80,
      wrapped: false,
      cells: Uint32List(0),
      combining: {},
      underlineColors: {},
      hyperlinks: {},
    ),
  ),
);

void main() {
  testWidgets(
    'latest rows render without fetching older rows; scroll loads earlier without jumping',
    (tester) async {
      final requests = <int>[];
      final deferred = <int, Completer<MobileTerminalHistoryPage>>{};
      final window = MobileTerminalHistoryWindow(
        initial: page(total - 300, total),
        loadPage: ({required before, required limit}) {
          requests.add(before);
          return (deferred[before] = Completer()).future;
        },
      );
      final scroll = ScrollController();
      addTearDown(window.dispose);
      addTearDown(scroll.dispose);
      await tester.pumpWidget(
        MaterialApp(
          home: Center(
            child: SizedBox(
              width: 360,
              height: 300,
              child: MobileTerminalHistoryViewport(
                window: window,
                controller: scroll,
                rowHeight: 20,
                rowBuilder: (_, row) => Text('row ${row.index}'),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('row 4499'), findsOneWidget);
      expect(requests, isEmpty);
      scroll.jumpTo(6100);
      await tester.pump();
      await tester.pump();
      expect(requests, [4200]);
      final before = scroll.offset;
      deferred[4200]!.complete(page(3800, 4200));
      await tester.pumpAndSettle();
      expect(scroll.offset, before);
      expect(find.text('row 4190'), findsOneWidget);
      scroll.jumpTo(0);
      await tester.pumpAndSettle();
      expect(find.text('row 4499'), findsOneWidget);
      expect(requests, [4200]);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  test(
    'deduplicates and bounds cache, validates page identity and retries',
    () async {
      final requests = <int>[];
      var wrong = false;
      final window = MobileTerminalHistoryWindow(
        initial: page(4200, total),
        maxCachedPages: 3,
        loadPage: ({required before, required limit}) async {
          requests.add(before);
          if (wrong) return page(4200, total);
          return page(before - limit < 0 ? 0 : before - limit, before);
        },
      );
      addTearDown(window.dispose);
      Future<void> flush() => Future<void>.delayed(Duration.zero);
      window.ensureViewport(4100, 4101, lookaheadRows: 0);
      window.ensureViewport(4100, 4101, lookaheadRows: 0);
      await flush();
      expect(requests, [4200]);
      expect(window.rowAt(4100)?.index, 4100);
      for (final row in [3700, 3300, 2900, 2500]) {
        window.ensureViewport(row, row, lookaheadRows: 0);
        await flush();
        expect(window.rowAt(row)?.index, row);
        expect(window.cachedPages, lessThanOrEqualTo(3));
      }
      expect(window.rowAt(4499)?.index, 4499);
      expect(window.rowAt(4100), isNull);
      wrong = true;
      window.ensureViewport(4100, 4100, lookaheadRows: 0);
      await flush();
      expect(window.failedAt(4100), isTrue);
      expect(window.rowAt(4100), isNull);
      wrong = false;
      window.retryAt(4100);
      await flush();
      expect(window.rowAt(4100)?.index, 4100);
      expect(window.failedAt(4100), isFalse);
    },
  );
}
