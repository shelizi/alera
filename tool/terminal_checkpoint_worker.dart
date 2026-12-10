// Pure-Dart Host sidecar. Build with the pinned xterm2_core package config.
// The caller supplies one bounded binary recording on stdin and receives
// one compressed snapshot bundle on stdout. No network, shell, file path,
// credentials, logs, or callbacks originate from the recorded terminal.
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:xterm2_core/xterm2_core.dart';

const maxInputBytes = 10 * 1024 * 1024;
const maxBundleBytes = 16 * 1024 * 1024;
const maxFrameBytes = 1024 * 1024;
const maxInflatedFrameBytes = 8 * 1024 * 1024;
const headerBytes = 16;

String encodeFrame(Map<String, Object?> frame) {
  final raw = utf8.encode(jsonEncode(frame));
  if (raw.length > maxInflatedFrameBytes) {
    throw const FormatException('Checkpoint frame exceeds budget');
  }
  final compressed = zlib.encode(raw);
  if (compressed.length > maxFrameBytes) {
    throw const FormatException('Compressed checkpoint frame exceeds budget');
  }
  return base64.encode(compressed);
}

Map<String, Object?>? compileCheckpoint(Uint8List bytes, int cols, int rows) {
  if (bytes.isEmpty ||
      bytes.length > maxInputBytes ||
      cols < 1 ||
      cols > 240 ||
      rows < 1 ||
      rows > 120) {
    return null;
  }
  final terminal = Terminal(
    maxLines: 40000,
    preserveOrphanCombiningMarks: true,
    reflowWithHiddenCursor: true,
    allowITerm2ClipboardCapture: false,
    allowKittyClipboard: false,
  );
  try {
    terminal.resize(cols, rows);
    // Incomplete or malformed UTF-8 needs the original streaming decoder.
    // Never produce a checkpoint by dropping the final partial scalar.
    terminal.write(utf8.decode(bytes));
    if (terminal.viewWidth != cols || terminal.viewHeight != rows) return null;
    final checkpoint = terminal.exportPortableCheckpoint();
    if (checkpoint == null) return null;
    final mainStart = checkpoint['mainStart'] as int;
    final mainTotal = checkpoint['mainTotal'] as int;
    if (mainStart == 0) return null;
    final initial = encodeFrame(checkpoint);
    // Only use the optimization when it actually reduces the first reply.
    if (initial.length >= ((bytes.length + 2) ~/ 3) * 4) return null;
    var total = initial.length;
    var before = mainStart;
    final pages = <Map<String, Object?>>[];
    while (before > 0) {
      final page = terminal.exportPortableHistoryPage(before);
      final start = page['start'] as int;
      final encoded = encodeFrame(page);
      total += encoded.length;
      if (total > maxBundleBytes || pages.length >= 2000) return null;
      pages.add({'start': start, 'end': before, 'frame': encoded});
      before = start;
    }
    return {
      'version': terminalPortableCheckpointVersion,
      'cols': cols,
      'rows': rows,
      'inputBytes': bytes.length,
      'mainStart': mainStart,
      'mainTotal': mainTotal,
      'initial': initial,
      'pages': pages,
    };
  } on FormatException {
    return null;
  } finally {
    terminal.dispose();
  }
}

Future<void> main() async {
  // ALVT, version u16, cols u16, rows u16, reserved u16, byte length u32.
  // All fields are little endian. EOF is mandatory, no trailing commands.
  try {
    final input = BytesBuilder(copy: false);
    await for (final chunk in stdin) {
      if (input.length + chunk.length > maxInputBytes + headerBytes) {
        throw const FormatException('Input budget exceeded');
      }
      input.add(chunk);
    }
    final data = input.takeBytes();
    if (data.length < headerBytes ||
        ascii.decode(data.sublist(0, 4)) != 'ALVT') {
      throw const FormatException('Bad checkpoint magic');
    }
    final header = ByteData.sublistView(data, 0, headerBytes);
    if (header.getUint16(4, Endian.little) != 1 ||
        header.getUint16(10, Endian.little) != 0 ||
        header.getUint32(12, Endian.little) != data.length - headerBytes) {
      throw const FormatException('Bad checkpoint framing');
    }
    final bundle = compileCheckpoint(
      Uint8List.sublistView(data, headerBytes),
      header.getUint16(6, Endian.little),
      header.getUint16(8, Endian.little),
    );
    stdout.write(jsonEncode(bundle ?? {'unsupported': true}));
    await stdout.flush();
  } on Object {
    // Never log the recording, encoded state, or exception details.
    exitCode = 2;
  }
}
