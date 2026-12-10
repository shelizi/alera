import 'dart:convert';

import 'package:alera_mobile/src/features/terminal/domain/terminal_utf8_stream.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('every split point of UTF-8 PTY output round-trips', () {
    const line = 'a\u2192b \u2713 \u{1f600} \u4e2d\u6587 \u2570\u2500\u256f';
    final bytes = utf8.encode(line);
    for (var cut = 0; cut <= bytes.length; cut++) {
      final decoder = TerminalUtf8Stream();
      expect(
        decoder.decode(bytes.sublist(0, cut)) +
            decoder.decode(bytes.sublist(cut)),
        line,
        reason: 'split at $cut',
      );
    }
    final decoder = TerminalUtf8Stream();
    expect(bytes.map((byte) => decoder.decode([byte])).join(), line);
  });

  test('snapshot reset drops a partial character from the old stream', () {
    final decoder = TerminalUtf8Stream();
    final bytes = utf8.encode('\u2192');
    expect(decoder.decode(bytes.sublist(0, 2)), isEmpty);
    decoder.reset();
    expect(decoder.decode(utf8.encode('ok')), 'ok');
  });

  test('malformed data does not poison later valid output', () {
    final decoder = TerminalUtf8Stream();
    expect(decoder.decode([0xff, 0x61]), '\ufffda');
    expect(decoder.decode(utf8.encode('\u4e2d')), '\u4e2d');
  });
}
