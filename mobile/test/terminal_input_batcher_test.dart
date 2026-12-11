import 'dart:async';

import 'package:alera_mobile/src/features/terminal/domain/terminal_input_batcher.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('Batches only keys belonging to the same attachment revision', () async {
    final sent = <(List<int>, int)>[];
    final batcher = TerminalInputBatcher((bytes, revision) async {
      sent.add((List<int>.of(bytes), revision));
    });
    final first = batcher.write([1], revision: 7);
    final second = batcher.write([2], revision: 7);
    final next = batcher.write([3], revision: 8);
    await Future.wait([first, second, next]);
    expect(sent.map((item) => item.$2), [7, 8]);
    expect(sent.map((item) => item.$1), [[1, 2], [3]]);
  });

  test('Flush before explicit input preserves order without waiting for ACK', () async {
    final acknowledgements = <Completer<void>>[];
    final sent = <List<int>>[];
    final batcher = TerminalInputBatcher((bytes, revision) {
      sent.add(List<int>.of(bytes));
      final ack = Completer<void>();
      acknowledgements.add(ack);
      return ack.future;
    });
    final first = batcher.write([1], revision: 4);
    batcher.flush();
    final second = batcher.write([2], revision: 4);
    batcher.flush();
    expect(sent, [[1], [2]]);
    for (final ack in acknowledgements) {
      ack.complete();
    }
    await Future.wait([first, second]);
  });

  test('Dispose cancels queued keys before a later attachment', () async {
    var calls = 0;
    final batcher = TerminalInputBatcher((bytes, revision) async {
      calls++;
    });
    final pending = batcher.write([1], revision: 1);
    batcher.dispose();
    await pending;
    await batcher.write([2], revision: 2);
    expect(calls, 0);
  });

  test('Oversized writes retain their originating attachment revision', () async {
    final sent = <(List<int>, int)>[];
    final batcher = TerminalInputBatcher((bytes, revision) async {
      sent.add((List<int>.of(bytes), revision));
    }, maxBatchBytes: 2);
    final first = batcher.write([1], revision: 3);
    final second = batcher.write([2, 3, 4], revision: 4);
    await Future.wait([first, second]);
    expect(sent.map((item) => item.$1), [[1], [2, 3, 4]]);
    expect(sent.map((item) => item.$2), [3, 4]);
  });
}
