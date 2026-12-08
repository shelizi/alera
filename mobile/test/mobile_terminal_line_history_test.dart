import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_terminal_line_history.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_lazy_terminal.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/core.dart';

class LineFixture {
  final lines = List.generate(
    1500,
    (i) => '\x1b[3${i % 8}mrow-$i ${'x' * (10 + i % 51)}\x1b[0m\r\n',
  );
  late final String prefix = lines.take(1200).join();
  late final String latest = '${lines.skip(1200).join()}prompt> ';
  late final Map<String, Object?> window = {
    'instanceId': 3,
    'startCursor': 0,
    'beforeCursor': prefix.length,
    'endCursor': prefix.length + latest.length,
    'cols': 80,
    'rows': 24,
  };
  int requests = 0;
  Future<void>? blocked;
  bool invalid = false;
  late final MobileTerminalLineHistory history =
      MobileTerminalLineHistory.fromReply(
        window,
        snapshot: ascii.encode(latest),
        cols: 80,
        rows: 24,
        read: (sent, before) async {
          requests++;
          expect(sent, window);
          await blocked;
          // Find the byte cursor's exact logical-line boundary.
          var pos = 0, endLine = 0;
          while (pos < before) {
            pos += lines[endLine++].length;
          }
          expect(pos, before);
          final startLine = (endLine - 500).clamp(0, endLine);
          final data = lines.sublist(startLine, endLine).join();
          final start = before - data.length;
          return {
            'window': window,
            'encoding': 'isolatedLinesV1',
            'startCursor': start,
            'endCursor': before,
            'rowCount': endLine - startLine,
            'hasEarlier': start > 0,
            'dataBase64': base64.encode(
              ascii.encode(invalid ? '\x1b[2J${data.substring(4)}' : data),
            ),
          };
        },
      );
}

void main() {
  test(
    'remote pages are lazy, exact after reflow and keep live parser',
    () async {
      final f = LineFixture();
      final lazy = MobileLazyTerminal()
        ..resize(80, 24)
        ..attachLineHistory(f.history)
        ..write(f.latest);
      final full =
          Terminal(
              maxLines: 40000,
              preserveOrphanCombiningMarks: true,
              reflowWithHiddenCursor: true,
            )
            ..resize(80, 24)
            ..write(f.prefix + f.latest);
      addTearDown(lazy.dispose);
      addTearDown(full.dispose);
      expect(f.requests, 0);
      expect(lazy.buffer.height, 301);
      lazy.resize(42, 32);
      full.resize(42, 32);
      expect(f.requests, 0);
      lazy.write('LIVE\r\n');
      full.write('LIVE\r\n');
      final anchor = lazy.buffer.lines[10];
      final pages = await Future.wait([
        lazy.fetchRemoteEarlier(),
        lazy.fetchRemoteEarlier(),
      ]);
      expect(f.requests, 1);
      expect(pages.first, same(pages.last));
      final added = lazy.applyRemoteEarlier(pages.first!);
      expect(added, greaterThan(500));
      expect(lazy.buffer.lines[10 + added], same(anchor));
      expect(lazy.applyRemoteEarlier(pages.last!), 0);
      // Width changes after the initial page must keep older lines exact.
      lazy.resize(60, 28);
      full.resize(60, 28);
      await lazy.hydrateRemoteHistory();
      expect(f.requests, 3);
      expect(lazy.hasRemoteHistory, isFalse);
      expect(lazy.buffer.height, full.buffer.height);
      expect(lazy.buffer.cursorX, full.buffer.cursorX);
      expect(lazy.buffer.cursorY, full.buffer.cursorY);
      for (var i = 0; i < full.buffer.height; i++) {
        final a = lazy.buffer.lines[i], b = full.buffer.lines[i];
        expect(a.length, b.length);
        expect(a.isWrapped, b.isWrapped);
        for (var col = 0; col < a.length; col++) {
          expect(
            [
              a.getContent(col),
              a.getForeground(col),
              a.getBackground(col),
              a.getAttributes(col),
            ],
            [
              b.getContent(col),
              b.getForeground(col),
              b.getBackground(col),
              b.getAttributes(col),
            ],
            reason: 'cell $i,$col',
          );
        }
      }
    },
  );

  test('clear cannot resurrect an in-flight remote page', () async {
    final f = LineFixture();
    final gate = Completer<void>();
    f.blocked = gate.future;
    final lazy = MobileLazyTerminal()
      ..resize(80, 24)
      ..attachLineHistory(f.history)
      ..write(f.latest);
    addTearDown(lazy.dispose);
    final pending = lazy.fetchRemoteEarlier();
    lazy.write('\x1b[3J');
    gate.complete();
    expect(await pending, isNull);
    expect(lazy.hasRemoteHistory, isFalse);
    expect(lazy.buffer.height, 24);
  });

  test(
    'unsafe history response fails closed without changing visible cells',
    () async {
      final f = LineFixture()..invalid = true;
      final lazy = MobileLazyTerminal()
        ..resize(80, 24)
        ..attachLineHistory(f.history)
        ..write(f.latest);
      addTearDown(lazy.dispose);
      await expectLater(lazy.fetchRemoteEarlier(), throwsFormatException);
      expect(lazy.buffer.height, 301);
      expect(lazy.hasRemoteHistory, isTrue);
      f.invalid = false;
      expect(await lazy.fetchRemoteEarlier(), isNotNull);
    },
  );
}
