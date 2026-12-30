import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/remote_client.dart';
import 'package:flutter/foundation.dart';
import 'package:xterm2/xterm.dart';

enum WebTerminalPhase { attaching, ready, failed }

/// Connects one emulator to one Host terminal tab.
class WebTerminalSession({
  required final MobileTerminalClient _client,
  required final String tabId,
}) {
  static const _scrollbackLines = 10000;
  static const _resizeDelay = Duration(milliseconds: 80);

  final ValueNotifier<WebTerminalPhase> phase = ValueNotifier(
    WebTerminalPhase.attaching,
  );
  Object? error;

  late final Terminal terminal = Terminal(maxLines: _scrollbackLines);
  StreamSubscription<MobileTerminalOutputEvent>? _output;
  late ByteConversionSink _decoder = _newDecoder();
  Timer? _resizeTimer;
  // Input frames must reach the Host in the order they were typed.
  Future<void> _writes = Future<void>.value();
  String? _sessionId;
  bool _disposed = false;

  String? get sessionId => _sessionId;

  Future<void> attach() async {
    try {
      // No viewport is stated yet: the Host would resize the live PTY to it.
      final session = await _client.attachTerminal(tabId);
      final attachment = session.attachment;
      final handoff = session.outputHandoff;
      if (_disposed) {
        handoff?.discard();
        await _client.detachTerminal(attachment.sessionId);
        return;
      }
      _sessionId = attachment.sessionId;
      _replay(
        attachment.snapshot,
        attachment.snapshotCols,
        attachment.snapshotRows,
      );
      _output = (handoff?.stream ?? _client.terminalOutput)
          .where((event) => event.sessionId == attachment.sessionId)
          .listen(_receive, onError: _fail);
      // Attached last, so replies to replayed queries never reach the shell.
      terminal.onOutput = _send;
      terminal.onResize = (cols, rows, _, _) => _resize(cols, rows);
      phase.value = WebTerminalPhase.ready;
    } on Object catch (failure) {
      _fail(failure);
    }
  }

  ByteConversionSink _newDecoder() => const Utf8Decoder(allowMalformed: true)
      .startChunkedConversion(
        StringConversionSink.fromStringSink(_TerminalStringSink(terminal)),
      );

  void _replay(List<int> bytes, int? cols, int? rows) {
    // Cursor moves only land correctly at the size that produced them.
    if (cols != null && rows != null) terminal.resize(cols, rows);
    _decoder.add(bytes);
  }

  void _receive(MobileTerminalOutputEvent event) {
    if (!event.replacesScrollback) {
      _decoder.add(event.data);
      return;
    }
    final cols = terminal.viewWidth;
    final rows = terminal.viewHeight;
    final onOutput = terminal.onOutput;
    final onResize = terminal.onResize;
    terminal
      ..onOutput = null
      ..onResize = null
      ..write('\x1bc\x1b[3J');
    _decoder = _newDecoder();
    _replay(event.data, event.snapshotCols, event.snapshotRows);
    terminal
      ..resize(cols, rows)
      ..onOutput = onOutput
      ..onResize = onResize;
  }

  void _send(String data) {
    final sessionId = _sessionId;
    if (sessionId == null || _disposed) return;
    _writes = _writes
        .then((_) => _client.writeTerminal(sessionId, utf8.encode(data)))
        .catchError(_fail);
  }

  /// Sends the bytes of a key that no keyboard typed.
  void press(List<int> bytes) => _send(utf8.decode(bytes));

  void _resize(int cols, int rows) {
    _resizeTimer?.cancel();
    _resizeTimer = Timer(_resizeDelay, () {
      final sessionId = _sessionId;
      if (sessionId == null || _disposed) return;
      unawaited(
        _client.resizeTerminal(sessionId, cols, rows).catchError(_fail),
      );
    });
  }

  void _fail(Object failure, [StackTrace? stackTrace]) {
    if (_disposed) return;
    error = failure;
    phase.value = WebTerminalPhase.failed;
  }

  void dispose() {
    if (_disposed) return;
    _disposed = true;
    _resizeTimer?.cancel();
    unawaited(_output?.cancel());
    final sessionId = _sessionId;
    if (sessionId != null) {
      // Detach only. The shell keeps running for the desktop and other clients.
      unawaited(_client.detachTerminal(sessionId).catchError((Object _) {}));
    }
    phase.dispose();
  }
}

class _TerminalStringSink(final Terminal _terminal) implements StringSink {
  @override
  void write(Object? object) => _terminal.write(object.toString());

  @override
  void writeAll(Iterable<Object?> objects, [String separator = '']) =>
      write(objects.join(separator));

  @override
  void writeCharCode(int charCode) => write(String.fromCharCode(charCode));

  @override
  void writeln([Object? object = '']) => write('$object\n');
}
