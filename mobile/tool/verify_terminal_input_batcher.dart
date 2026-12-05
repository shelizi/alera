import 'dart:async';

import '../lib/src/features/terminal/domain/terminal_input_batcher.dart';

void check(bool ok, String label) {
  if (!ok) throw StateError(label);
}

Future<void> main() async {
  var checks = 0;
  final writes = <List<int>>[];
  final acks = <Completer<void>>[];
  final batcher = TerminalInputBatcher((bytes) {
    writes.add(List<int>.of(bytes));
    final ack = Completer<void>();
    acks.add(ack);
    return ack.future;
  }, maxBatchBytes: 16);

  final inputs = List.generate(12, (i) => batcher.write([i]));
  check(writes.isEmpty, 'no eager send');
  checks++;
  await Future<void>.delayed(Duration.zero);
  check(
    writes.length == 1 &&
        writes.single.join(',') == List.generate(12, (i) => i).join(','),
    '12 writes become 1',
  );
  checks++;
  final next = batcher.write([99]);
  await Future<void>.delayed(Duration.zero);
  check(writes.length == 2 && !acks.first.isCompleted, 'no ACK serialization');
  checks++;
  final raw = batcher.write([7, 8]);
  batcher.flush();
  check(
    writes.length == 3 && writes.last.join(',') == '7,8',
    'flush before paste',
  );
  checks++;
  final after = batcher.write([9]);
  await Future<void>.delayed(Duration.zero);
  check(
    writes.length == 4 && writes.last.single == 9,
    'stale scheduled flush does not steal later batch',
  );
  checks++;
  final large = batcher.write(List.filled(12, 1));
  final overflow = batcher.write(List.filled(12, 2));
  await Future<void>.delayed(Duration.zero);
  check(
    writes.length == 6 && writes[4].length == 12 && writes[5].length == 12,
    'bound pending bytes',
  );
  checks++;
  for (final ack in acks) {
    ack.complete();
  }
  await Future.wait([...inputs, next, raw, after, large, overflow]);
  final cancelled = batcher.write([3]);
  batcher.dispose();
  await cancelled;
  await batcher.write([4]);
  await Future<void>.delayed(Duration.zero);
  check(writes.length == 6, 'no sends after dispose');
  checks++;
  final failed = TerminalInputBatcher(
    (_) async => throw StateError('send failed'),
  );
  final errors = await Future.wait(
    List.generate(3, (_) async {
      try {
        await failed.write([1]);
        return false;
      } on StateError {
        return true;
      }
    }),
  );
  check(errors.every((e) => e), 'all batched callers observe send failure');
  checks++;
  failed.dispose();
  print(
    '$checks input batching checks passed; 12 same-turn writes -> 1 request',
  );
}
