import 'dart:convert';

import 'package:flutter/foundation.dart' show compute;
import 'package:flutter_riverpod/flutter_riverpod.dart';

typedef TerminalSnapshotDecoder = Future<String> Function(
  List<int> bytes,
  int end,
);

/// Small snapshots avoid isolate startup overhead. Large ones decode their
/// stable prefix on a worker while the UI retains only a tiny UTF-8 boundary.
const terminalSnapshotWorkerThreshold = 64 * 1024;

/// A non-continuation byte starts the local suffix. Completing or replacing a
/// partial scalar immediately before it is equivalent to closing the prefix.
/// Keep up to four final bytes on the original streaming decoder, including
/// incomplete Unicode scalars. Unusual all-continuation tails take the
/// conservative streaming path rather than guessing a malformed boundary.
int terminalSnapshotWorkerBoundary(List<int> bytes) {
  if (bytes.length <= terminalSnapshotWorkerThreshold) return 0;
  for (var i = bytes.length - 1; i >= bytes.length - 4; i--) {
    if ((bytes[i] & 0xc0) != 0x80) return i;
  }
  return 0;
}

String decodeTerminalSnapshotPrefix(List<int> bytes, int end) =>
    const Utf8Decoder(allowMalformed: true).convert(bytes, 0, end);

String _decode((List<int>, int) request) =>
    decodeTerminalSnapshotPrefix(request.$1, request.$2);

Future<String> decodeTerminalSnapshotInWorker(List<int> bytes, int end) =>
    compute(_decode, (bytes, end), debugLabel: 'terminal-snapshot');

/// Injectable for deterministic widget tests, backed by an isolate in the app.
final terminalSnapshotDecoderProvider = Provider<TerminalSnapshotDecoder>(
  (ref) => decodeTerminalSnapshotInWorker,
);
