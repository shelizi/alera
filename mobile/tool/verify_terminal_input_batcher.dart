import 'dart:async';
import 'dart:io';

import 'package:alera_mobile/src/features/terminal/domain/terminal_input_batcher.dart';

void check(bool ok, String label) {
  if (!ok) throw StateError(label);
}

Future<void> main() async {
  var checks = 0;
  final writes = <(List<int>, int)>[];
  final acks = <Completer<void>>[];
  final batcher = TerminalInputBatcher((bytes, revision) {
    writes.add((List<int>.of(bytes), revision));
    final ack = Completer<void>();
    acks.add(ack);
    return ack.future;
  }, maxBatchBytes: 16);

  const revision = 3;
  final inputs = List.generate(
    12,
    (i) => batcher.write([i], revision: revision),
  );
  check(writes.isEmpty, 'no eager send');
  checks++;
  await Future<void>.delayed(Duration.zero);
  check(
    writes.length == 1 &&
        writes.single.$2 == revision &&
        writes.single.$1.join(',') == List.generate(12, (i) => i).join(','),
    '12 writes become 1',
  );
  checks++;
  final next = batcher.write([99], revision: revision);
  await Future<void>.delayed(Duration.zero);
  check(
    writes.length == 2 && writes.last.$2 == revision && !acks.first.isCompleted,
    'no ACK serialization',
  );
  checks++;
  final raw = batcher.write([7, 8], revision: revision);
  batcher.flush();
  check(
    writes.length == 3 && writes.last.$1.join(',') == '7,8',
    'flush before paste',
  );
  checks++;
  final after = batcher.write([9], revision: revision);
  await Future<void>.delayed(Duration.zero);
  check(
    writes.length == 4 && writes.last.$1.single == 9,
    'stale scheduled flush does not steal later batch',
  );
  checks++;
  final switched = batcher.write([5], revision: revision + 1);
  await Future<void>.delayed(Duration.zero);
  check(
    writes.length == 5 &&
        writes.last.$2 == revision + 1 &&
        writes.last.$1.single == 5,
    'a new attachment revision is not merged into the previous batch',
  );
  checks++;
  final large = batcher.write(List.filled(12, 1), revision: revision);
  final overflow = batcher.write(List.filled(12, 2), revision: revision);
  await Future<void>.delayed(Duration.zero);
  check(
    writes.length == 7 &&
        writes[5].$1.length == 12 &&
        writes[6].$1.length == 12 &&
        writes[5].$2 == revision &&
        writes[6].$2 == revision,
    'bound pending bytes',
  );
  checks++;
  for (final ack in acks) {
    ack.complete();
  }
  await Future.wait([...inputs, next, raw, after, switched, large, overflow]);
  final cancelled = batcher.write([3], revision: revision);
  batcher.dispose();
  await cancelled;
  await batcher.write([4], revision: revision);
  await Future<void>.delayed(Duration.zero);
  check(writes.length == 7, 'no sends after dispose');
  checks++;
  final failed = TerminalInputBatcher(
    (bytes, revision) async => throw StateError('send failed'),
  );
  final errors = await Future.wait(
    List.generate(3, (_) async {
      try {
        await failed.write([1], revision: revision);
        return false;
      } on StateError {
        return true;
      }
    }),
  );
  check(errors.every((e) => e), 'all batched callers observe send failure');
  checks++;
  failed.dispose();
  stdout.writeln(
    '$checks input batching checks passed; 12 same-turn writes -> 1 request',
  );
}
