import 'dart:convert';
import 'dart:math';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/terminal/domain/terminal_snapshot_decoder.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('real isolate decodes a large mixed UTF-8 and ANSI snapshot', () async {
    final text = '\x1b[32mterminal 中文😀\x1b[0m\r\n' * 10000;
    final bytes = Uint8List.fromList(utf8.encode(text)).asUnmodifiableView();
    final end = terminalSnapshotWorkerBoundary(bytes);
    expect(end, greaterThan(terminalSnapshotWorkerThreshold));
    expect(
      await decodeTerminalSnapshotInWorker(bytes, end),
      utf8.decode(bytes.sublist(0, end)),
    );
  });

  test('small and ambiguous malformed tails use the streaming path', () {
    expect(terminalSnapshotWorkerBoundary(utf8.encode('中文')), 0);
    final bytes = Uint8List(terminalSnapshotWorkerThreshold + 8)
      ..fillRange(0, terminalSnapshotWorkerThreshold + 8, 0x80);
    expect(terminalSnapshotWorkerBoundary(bytes), 0);
  });

  test(
    'split decoding matches continuous UTF-8 for mixed and malformed bytes',
    () {
      final prefix = utf8.encode(
        '\ufeff${'a' * (terminalSnapshotWorkerThreshold + 8)}',
      );
      final random = Random(73);
      final cases = <List<int>>[
        [0xef, 0xbb, 0xbf], // BOM inside the stream must not disappear.
        [0xe4], [0xe4, 0xb8], [0xf0, 0x9f, 0x98],
        [0xc2, 0x41], [0xe0, 0x80, 0x41], [0xed, 0xa0, 0x80],
        [0xff, 0x80], [0xf4, 0x90, 0x80], [0xf0, 0x80, 0x80, 0x41],
        for (var i = 0; i < 128; i++)
          List.generate(1 + random.nextInt(8), (_) => random.nextInt(256)),
      ];
      for (final tail in cases) {
        final bytes = Uint8List.fromList([...prefix, ...tail]);
        final live = [0x80, 0xad, 0x80, ...utf8.encode('\ufeff中文😀')];
        final original = StringBuffer();
        final originalDecoder = const Utf8Decoder(
          allowMalformed: true,
        ).startChunkedConversion(StringConversionSink.fromStringSink(original));
        originalDecoder.add(bytes);
        originalDecoder.add(live);
        originalDecoder.close();

        final end = terminalSnapshotWorkerBoundary(bytes);
        if (end == 0) continue;
        final local = StringBuffer();
        final localDecoder = const Utf8Decoder(allowMalformed: true)
            .startChunkedConversion(StringConversionSink.fromStringSink(local));
        localDecoder.add(const [0x20]); // prime without restarting BOM handling
        localDecoder.add(bytes.sublist(end));
        localDecoder.add(live);
        localDecoder.close();
        final actual =
            decodeTerminalSnapshotPrefix(bytes, end) +
            local.toString().substring(1);
        expect(actual, original.toString(), reason: 'tail: $tail');
      }
    },
  );
}
