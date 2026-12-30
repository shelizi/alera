import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/terminal_output_pacer.dart';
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

  /// How long a terminal goes on after it was hidden. A short look at a chat
  /// then costs nothing, and a program that just started still gets answers to
  /// what it asks the terminal.
  static const hiddenGrace = Duration(seconds: 3);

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

  late final _pacer = TerminalOutputPacer(_receive);

  /// Null when the Host cannot pause. Hidden output then just keeps coming.
  late MobileTerminalOutputControl? _outputControl = switch (_client) {
    final MobileTerminalOutputControl control => control,
    _ => null,
  };
  Timer? _hiddenTimer;
  bool _visible = true;
  bool _wantsPause = false;
  bool _paused = false;
  bool _changingPause = false;

  /// Whether the emulator is reading output, so that what it says is an answer
  /// to a program and not a key.
  bool _reading = false;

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
          .listen(_pacer.add, onError: _fail);
      // Attached last, so replies to replayed queries never reach the shell.
      terminal.onOutput = _send;
      terminal.onResize = (cols, rows, _, _) => _resize(cols, rows);
      phase.value = WebTerminalPhase.ready;
      if (!_visible) _pauseSoon();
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

  /// Whether somebody can see this terminal. The Host keeps the output of a
  /// hidden one and sends what was missed when it is shown again.
  void setVisible(bool visible) {
    if (_disposed || visible == _visible) return;
    _visible = visible;
    _hiddenTimer?.cancel();
    if (!visible) {
      _pauseSoon();
      return;
    }
    _wantsPause = false;
    unawaited(_changePause());
  }

  void _pauseSoon() {
    if (_sessionId == null) return;
    _hiddenTimer?.cancel();
    _hiddenTimer = Timer(hiddenGrace, () {
      _wantsPause = true;
      unawaited(_changePause());
    });
  }

  /// One request at a time, so a quick change of mind cannot arrive reversed.
  Future<void> _changePause() async {
    final sessionId = _sessionId;
    if (sessionId == null || _changingPause) return;
    _changingPause = true;
    try {
      while (!_disposed && _paused != _wantsPause) {
        final control = _outputControl;
        if (control == null) return;
        final pause = _wantsPause;
        try {
          await control.setTerminalOutputPaused(sessionId, pause);
        } on Object catch (failure) {
          if (!pause) {
            // Without the missed output the screen would be wrong for good.
            _fail(failure);
            return;
          }
          if (failure is! TimeoutException) {
            _outputControl = null;
            return;
          }
          // The Host may have paused after all, so it is resumed later.
        }
        _paused = pause;
      }
    } finally {
      _changingPause = false;
    }
  }

  void _receive(MobileTerminalOutputEvent event) {
    _reading = true;
    try {
      _read(event);
    } finally {
      _reading = false;
    }
  }

  void _read(MobileTerminalOutputEvent event) {
    if (!event.replacesScrollback) {
      final onOutput = terminal.onOutput;
      // The shell would take an answer that comes this late for typed text.
      if (event.catchesUp) terminal.onOutput = null;
      _decoder.add(event.data);
      terminal.onOutput = onOutput;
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
    if (!_reading && !_isMouseReport(data)) _pacer.keyPressed();
    _writes = _writes
        .then((_) => _client.writeTerminal(sessionId, utf8.encode(data)))
        .catchError(_fail);
  }

  /// Moving the mouse sends far more of these than anyone types keys.
  static bool _isMouseReport(String data) =>
      data.startsWith('\x1b[<') || data.startsWith('\x1b[M');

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
    _hiddenTimer?.cancel();
    _pacer.dispose();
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
