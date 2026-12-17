import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/terminal/domain/terminal_utf8_stream.dart';

void check(bool ok, String label) {
  if (!ok) throw StateError(label);
}

void main() {
  const line = 'a\u2192b \u2713 \u{1f600} \u4e2d\u6587 \u2570\u2500\u256f';
  final bytes = utf8.encode(line);
  var count = 0;
  for (var cut = 0; cut <= bytes.length; cut++) {
    final decoder = TerminalUtf8Stream();
    check(
      decoder.decode(bytes.sublist(0, cut)) +
              decoder.decode(bytes.sublist(cut)) ==
          line,
      'split at $cut',
    );
    count++;
  }
  final decoder = TerminalUtf8Stream();
  check(
    bytes.map((byte) => decoder.decode([byte])).join() == line,
    'single byte frames',
  );
  count++;
  check(
    decoder.decode(utf8.encode('\u2192').sublist(0, 2)).isEmpty,
    'partial character',
  );
  decoder.reset();
  check(decoder.decode(utf8.encode('ok')) == 'ok', 'snapshot reset');
  count += 2;
  check(decoder.decode([0xff, 0x61]) == '\ufffda', 'malformed frame');
  check(decoder.decode(utf8.encode('\u4e2d')) == '\u4e2d', 'recovery');
  count += 2;
  stdout.writeln('$count UTF-8 stream checks passed');
}
