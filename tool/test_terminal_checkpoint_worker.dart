// Standalone integration test: launches the compiled Host worker, speaks
// binary protocol, restores a real xterm, and compares its subsequent VT
// behavior to a complete local replay. No actual user history is used.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:xterm2_core/xterm2_core.dart';

void check(bool condition, String reason) {
  if (!condition) throw StateError(reason);
}

Terminal makeTerminal() => Terminal(
  maxLines: 40000,
  preserveOrphanCombiningMarks: true,
  reflowWithHiddenCursor: true,
  allowITerm2ClipboardCapture: false,
  allowKittyClipboard: false,
);

Map<String, Object?> decodeFrame(Object? encoded) =>
    jsonDecode(utf8.decode(zlib.decode(base64.decode(encoded as String))))
        as Map<String, Object?>;

Future<Map<String, Object?>> runWorker(String exe, String text) async {
  final bytes = utf8.encode(text);
  final header = ByteData(16)
    ..setUint32(0, 0x54564c41, Endian.little)
    ..setUint16(4, 1, Endian.little)
    ..setUint16(6, 80, Endian.little)
    ..setUint16(8, 24, Endian.little)
    ..setUint32(12, bytes.length, Endian.little);
  final proc = await Process.start(exe, []);
  try {
    final output = proc.stdout.fold<BytesBuilder>(BytesBuilder(), (b, data) {
      check(
        b.length + data.length <= 17 * 1024 * 1024,
        'oversized worker reply',
      );
      return b..add(data);
    });
    final errors = proc.stderr.drain<void>();
    proc.stdin.add(header.buffer.asUint8List());
    proc.stdin.add(bytes);
    await proc.stdin.close();
    final wire = (await output.timeout(const Duration(seconds: 20)))
        .takeBytes();
    check(
      await proc.exitCode.timeout(const Duration(seconds: 5)) == 0,
      'worker exit',
    );
    await errors;
    return jsonDecode(utf8.decode(wire)) as Map<String, Object?>;
  } finally {
    proc.kill();
  }
}

void compare(Buffer a, Buffer b) {
  check(a.height == b.height, 'row count');
  check(
    jsonEncode(a.exportCheckpointState()) ==
        jsonEncode(b.exportCheckpointState()),
    'cursor state',
  );
  for (var r = 0; r < a.height; r++) {
    final x = a.lines[r], y = b.lines[r];
    check(x.length == y.length && x.isWrapped == y.isWrapped, 'row geometry');
    for (var c = 0; c < x.length; c++) {
      check(
        x.getContent(c) == y.getContent(c) &&
            x.getForeground(c) == y.getForeground(c) &&
            x.getBackground(c) == y.getBackground(c) &&
            x.getAttributes(c) == y.getAttributes(c) &&
            x.getUnderlineColor(c) == y.getUnderlineColor(c) &&
            x.getCombiningCharacters(c) == y.getCombiningCharacters(c),
        'cell mismatch',
      );
    }
  }
}

Future<void> main(List<String> args) async {
  if (args.length != 1)
    throw ArgumentError('Supply built checkpoint worker path');
  final history = List.generate(
    12000,
    (i) =>
        '\x1b[38;2;25;160;220mrow-$i 中文👋 e\u0301 ${'text ' * (i % 19)}\x1b[0m\r\n',
  ).join();
  final recording =
      '$history\x1b[?2004h\x1b[?1h\x1b[>1u\x1b]2;專案\x07'
      '\x1b[?1049h\x1b[2J\x1b[?25l\x1b[3;5Hworking\x1b7'
      '\x1b[?2026h\x1b[1;1Hnew screen\x1b[?2026l';
  final clock = Stopwatch()..start();
  final bundle = await runWorker(args.single, recording);
  final elapsed = clock.elapsedMilliseconds;
  check(
    bundle['version'] == terminalPortableCheckpointVersion,
    'worker version',
  );
  final state = decodeFrame(bundle['initial']);
  final original = makeTerminal()
    ..resize(80, 24)
    ..write(recording);
  final restored = makeTerminal();
  try {
    final actual = <String>[], expected = <String>[];
    restored.onOutput = actual.add;
    original.onOutput = expected.add;
    restored.restorePortableCheckpoint(state);
    check(actual.isEmpty, 'historical output must be silent');
    check(restored.isUsingAltBuffer, 'active alternate screen');
    compare(restored.altBuffer, original.altBuffer);
    final initialRows = restored.mainBuffer.height;
    var before = state['mainStart'] as int;
    for (final raw in bundle['pages'] as List) {
      final frame = decodeFrame((raw as Map)['frame']);
      check(
        frame['end'] == before &&
            raw['end'] == before &&
            raw['start'] == frame['start'],
        'page order',
      );
      final rows = decodePortableCheckpointRows(frame['rows']);
      check(rows.length == before - (frame['start'] as int), 'page rows');
      restored.mainBuffer.lines.replaceWith([
        ...rows,
        ...restored.mainBuffer.lines.toList(),
      ]);
      before = frame['start'] as int;
    }
    check(before == 0, 'all pages delivered');
    compare(restored.mainBuffer, original.mainBuffer);
    const next = '\x1b8\x1b[6n\x1b[?u\x1b[?1049l\x1b[6n\r\nlive 中文';
    restored.write(next);
    original.write(next);
    check(jsonEncode(actual) == jsonEncode(expected), 'PTY reply state');
    compare(restored.mainBuffer, original.mainBuffer);
    compare(restored.altBuffer, original.altBuffer);
    final total = utf8.encode(recording).length;
    final first = base64.decode(bundle['initial'] as String).length;
    stdout.writeln(
      jsonEncode({
        'inputBytes': total,
        'initialCompressedBytes': first,
        'initialBase64Bytes': (bundle['initial'] as String).length,
        'initialRows': initialRows,
        'totalMainRows': bundle['mainTotal'],
        'pages': (bundle['pages'] as List).length,
        'workerMs': elapsed,
        'liveRepliesMatch': true,
        'allCellsMatch': true,
      }),
    );
  } finally {
    original.dispose();
    restored.dispose();
  }
  for (final suffix in [
    '\x1b[3',
    '\x1b[?2026h',
    '\x1b]8;;https://example.org\x1b\\link',
  ]) {
    final reply = await runWorker(args.single, history + suffix);
    check(reply['unsupported'] == true, 'unsafe checkpoint accepted');
  }
  stdout.writeln('checkpoint worker integration passed');
}
