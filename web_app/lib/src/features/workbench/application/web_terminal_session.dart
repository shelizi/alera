import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/version/application/page_work.dart';
import 'package:alera_web/src/features/workbench/application/terminal_output_pacer.dart';
import 'package:alera_web/src/features/workbench/domain/typed_line.dart';
import 'package:flutter/foundation.dart';
import 'package:xterm2/xterm.dart';

enum WebTerminalPhase { attaching, ready, failed }

/// Connects one emulator to one Host terminal tab.
class WebTerminalSession({
  required final MobileTerminalClient _client,
  required final String tabId,
  final PageWork? _work,
}) {
  static const _scrollbackLines = 10000;
  static const _resizeDelay = Duration(milliseconds: 80);

  /// How often an attach or a resume without an answer is asked again before
  /// the user is asked to do it.
  static const _unansweredRetries = 2;

  /// How long a terminal goes on after it was hidden. A short look at a chat
  /// then costs nothing, and a program that just started still gets answers to
  /// what it asks the terminal.
  static const hiddenGrace = Duration(seconds: 3);

  final ValueNotifier<WebTerminalPhase> phase = ValueNotifier(
    WebTerminalPhase.attaching,
  );
  Object? error;

  /// Whether the screen is one that was kept and the Host was not heard yet.
  /// Keys would answer something that may be gone, so they lead nowhere.
  final ValueNotifier<bool> catchingUp = ValueNotifier(false);

  late final Terminal terminal = Terminal(maxLines: _scrollbackLines);
  StreamSubscription<MobileTerminalOutputEvent>? _output;
  late ByteConversionSink _decoder = _newDecoder();
  Timer? _resizeTimer;
  // Input frames must reach the Host in the order they were typed.
  Future<void> _writes = Future<void>.value();
  String? _sessionId;
  bool _disposed = false;

  /// Whether the Host sends output here and takes what is typed.
  bool _attached = false;
  int _unanswered = 0;

  /// Counts the times this was attached or released, so that an answer to an
  /// earlier one is told apart.
  int _turn = 0;

  /// Letting go and attaching again must reach the Host in that order.
  Future<void>? _hostTurns;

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

  /// A line typed here and not sent. It stays on the Host, but a reload would
  /// take the page away in the middle of it.
  bool _lineTyped = false;

  late final void Function()? _unwatch = _work?.watch(
    () => _lineTyped,
    lost: false,
  );

  String? get sessionId => _sessionId;

  /// Also attaches one again that was released. Its screen stays until the
  /// Host sends the present one.
  Future<void> attach() {
    final turn = ++_turn;
    final kept = phase.value == .ready;
    if (kept) catchingUp.value = true;
    return _hostTurns =
        _hostTurns?.then((_) => _attach(turn, kept: kept)) ??
        _attach(turn, kept: kept);
  }

  Future<void> _attach(int turn, {required bool kept}) async {
    if (_disposed || turn != _turn) return;
    try {
      // No viewport is stated yet: the Host would resize the live PTY to it.
      final session = await _client.attachTerminal(tabId);
      final attachment = session.attachment;
      final handoff = session.outputHandoff;
      if (_disposed || turn != _turn) {
        handoff?.discard();
        await _client.detachTerminal(attachment.sessionId);
        return;
      }
      _sessionId = attachment.sessionId;
      _attached = true;
      final cols = terminal.viewWidth;
      final rows = terminal.viewHeight;
      if (kept) {
        terminal.write(_clear);
        _decoder = _newDecoder();
      }
      _replay(
        attachment.snapshot,
        attachment.snapshotCols,
        attachment.snapshotRows,
      );
      if (kept) {
        terminal.resize(cols, rows);
        // The size went back to the desktop when this was released.
        _resize(cols, rows);
      }
      _output = (handoff?.stream ?? _client.terminalOutput)
          .where((event) => event.sessionId == attachment.sessionId)
          .listen(_pacer.add, onError: _fail);
      // Attached last, so replies to replayed queries never reach the shell.
      terminal.onOutput = _send;
      terminal.onResize = (cols, rows, _, _) => _resize(cols, rows);
      phase.value = WebTerminalPhase.ready;
      catchingUp.value = false;
      _unanswered = 0;
      if (!_visible) _pauseSoon();
    } on TimeoutException catch (failure) {
      if (turn != _turn || _disposed) return;
      if (++_unanswered > _unansweredRetries) return _fail(failure);
      await _attach(turn, kept: kept);
    } on Object catch (failure) {
      if (turn == _turn) _fail(failure);
    }
  }

  /// Lets go of the Host and keeps the screen for the next [attach]. The Host
  /// then sends nothing here, and the desktop gets its size back.
  void release() {
    if (_disposed) return;
    _turn++;
    _letGo();
    _visible = true;
    _wantsPause = _paused = false;
    catchingUp.value = false;
  }

  void _letGo() {
    _resizeTimer?.cancel();
    _hiddenTimer?.cancel();
    _pacer.clear();
    unawaited(_output?.cancel());
    _output = null;
    terminal
      ..onOutput = null
      ..onResize = null;
    final sessionId = _sessionId;
    if (!_attached || sessionId == null) return;
    _attached = false;
    // Detach only. The shell keeps running for the desktop and other clients.
    // Sent at once, or a new terminal of the same tab could attach before it.
    _hostTurns = _client.detachTerminal(sessionId).catchError((Object _) {});
  }

  /// Resets the terminal and drops its scrollback.
  static const _clear = '\x1bc\x1b[3J';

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
    if (!_attached) return;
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
      while (!_disposed && _attached && _paused != _wantsPause) {
        final turn = _turn;
        final control = _outputControl;
        if (control == null) return;
        final pause = _wantsPause;
        try {
          await control.setTerminalOutputPaused(sessionId, pause);
        } on Object catch (failure) {
          if (turn != _turn) continue;
          if (!pause) {
            // Without the missed output the screen would be wrong for good. A
            // reply that got lost costs a new attach, and no click.
            if (failure is TimeoutException &&
                ++_unanswered <= _unansweredRetries) {
              final visible = _visible;
              release();
              _visible = visible;
              attach().ignore();
            } else {
              _fail(failure);
            }
            return;
          }
          if (failure is! TimeoutException) {
            _outputControl = null;
            return;
          }
          // The Host may have paused after all, so it is resumed later.
        }
        if (turn == _turn) _paused = pause;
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
      ..write(_clear);
    _decoder = _newDecoder();
    _replay(event.data, event.snapshotCols, event.snapshotRows);
    terminal
      ..resize(cols, rows)
      ..onOutput = onOutput
      ..onResize = onResize;
  }

  void _send(String data) {
    final sessionId = _sessionId;
    if (sessionId == null || !_attached) return;
    if (!_reading && !_isMouseReport(data)) {
      _pacer.keyPressed();
      _unwatch;
      _lineTyped = lineTyped(_lineTyped, data);
    }
    _writes = _writes
        .then((_) => _client.writeTerminal(sessionId, utf8.encode(data)))
        .catchError(_failNow());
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
      if (sessionId == null || !_attached) return;
      unawaited(
        _client.resizeTerminal(sessionId, cols, rows).catchError(_failNow()),
      );
    });
  }

  /// Fails what was asked in this turn, and not a screen that is only kept.
  void Function(Object, StackTrace) _failNow() {
    final turn = _turn;
    return (failure, stackTrace) {
      // A late reply on a slow path says nothing about the terminal. A dead
      // connection is noticed and replaced on its own, and what was typed is
      // never sent twice: the screen shows whether it arrived.
      if (failure is TimeoutException) return;
      if (turn == _turn) _fail(failure, stackTrace);
    };
  }

  void _fail(Object failure, [StackTrace? stackTrace]) {
    if (_disposed) return;
    catchingUp.value = false;
    error = failure;
    phase.value = WebTerminalPhase.failed;
  }

  void dispose() {
    if (_disposed) return;
    _disposed = true;
    _unwatch?.call();
    _letGo();
    phase.dispose();
    catchingUp.dispose();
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
