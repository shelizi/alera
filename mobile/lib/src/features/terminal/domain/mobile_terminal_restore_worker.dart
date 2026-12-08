import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:xterm2/core.dart';

import 'mobile_lazy_terminal.dart';

// Keep small restores on the existing streaming path. Isolate startup and
// ownership transfer are justified for large recordings, not a new shell.
const mobileTerminalRestoreWorkerThreshold = 512 * 1024;
const mobileTerminalRestoreWorkerMaxBytes = 16 * 1024 * 1024;

typedef MobileTerminalRestoreWorker = Future<Terminal> Function(
  Uint8List prefix,
  int cols,
  int rows,
);

final mobileTerminalRestoreWorkerProvider =
    Provider<MobileTerminalRestoreWorker>(
      (ref) => restoreMobileTerminalInWorker,
    );

/// Move the actual parser, main/alternate buffers, cursor and modes to the
/// caller, rather than reconstructing a live terminal from display-only rows.
/// Native compute transfers ownership on isolate exit. No duplicate replay.
/// A non-transferable parser state (e.g. active synchronized update timer)
/// must fall back to the existing streaming replay, never approximate it.
Future<Terminal> restoreMobileTerminalInWorker(
  Uint8List prefix,
  int cols,
  int rows,
) {
  if (kIsWeb ||
      prefix.length > mobileTerminalRestoreWorkerMaxBytes ||
      cols < 1 ||
      cols > 1024 ||
      rows < 1 ||
      rows > 512) {
    throw ArgumentError('Terminal worker restore outside supported limits');
  }
  return compute(_restore, (
    prefix,
    cols,
    rows,
  ), debugLabel: 'mobile-terminal-restore');
}

void denyMobileTerminalClipboard(String selector, String text) {}
String? denyMobileTerminalClipboardQuery(String selector) => null;

Terminal _restore((Uint8List, int, int) request) {
  final (prefix, cols, rows) = request;
  final terminal = MobileLazyTerminal();
  try {
    terminal.resize(cols, rows);
    terminal.write(const Utf8Decoder(allowMalformed: true).convert(prefix));
    // Synchronized updates may own a live Timer. Never send one to the UI
    // isolate; the caller can replay this recording by the original route.
    if (terminal.synchronizedUpdateMode) {
      throw StateError('Active synchronized update requires local replay');
    }
    if (prefix.length >= mobileTerminalRestoreWorkerThreshold) {
      terminal.verifyReplayPrefix(prefix);
      terminal.deferHistory();
    }
    return terminal;
  } catch (_) {
    terminal.dispose();
    rethrow;
  }
}
