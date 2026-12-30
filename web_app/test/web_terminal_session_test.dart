import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/web_terminal_session.dart';
import 'package:flutter_test/flutter_test.dart';

class _FakeTerminalClient extends Fake
    implements MobileTerminalClient, MobileTerminalOutputControl {
  final output = StreamController<MobileTerminalOutputEvent>.broadcast(
    sync: true,
  );
  final written = <String>[];
  final detached = <String>[];
  List<int> snapshot = const [];
  Completer<void>? gate;
  Object? writeError;

  /// What was asked about the output, and how the Host answers it.
  final pauses = <bool>[];
  Future<void> Function(bool paused)? onPause;

  @override
  Future<void> setTerminalOutputPaused(String sessionId, bool paused) async {
    pauses.add(paused);
    await onPause?.call(paused);
  }

  @override
  Stream<MobileTerminalOutputEvent> get terminalOutput => output.stream;

  @override
  Future<MobileTerminalSession> attachTerminal(
    String tabId, {
    int? cols,
    int? rows,
  }) async {
    expect((cols, rows), (null, null));
    await gate?.future;
    return MobileTerminalSession(
      tab: WorkspaceTabSummary(
        id: tabId,
        workspaceId: 'workspace',
        kind: 'terminal',
        title: 'Terminal',
        payload: const {},
      ),
      attachment: MobileTerminalAttachment(
        sessionId: 'session',
        created: false,
        running: true,
        snapshot: snapshot,
        snapshotCols: 40,
        snapshotRows: 10,
      ),
    );
  }

  @override
  Future<void> writeTerminal(
    String sessionId,
    List<int> bytes, {
    bool bracketedPaste = false,
    bool deferredEnter = false,
  }) async {
    if (writeError case final error?) throw error;
    // The first write is the slowest, so unordered sends would swap.
    await Future<void>.delayed(Duration(milliseconds: written.isEmpty ? 5 : 0));
    written.add(utf8.decode(bytes));
  }

  @override
  Future<void> detachTerminal(String sessionId) async =>
      detached.add(sessionId);

  void emit(List<int> bytes, {bool replaces = false, bool catchesUp = false}) =>
      output.add(
        MobileTerminalOutputEvent(
          'session',
          Uint8List.fromList(bytes),
          replacesScrollback: replaces,
          catchesUp: catchesUp,
          snapshotCols: replaces ? 40 : null,
          snapshotRows: replaces ? 10 : null,
        ),
      );
}

void main() {
  late _FakeTerminalClient client;
  late WebTerminalSession session;

  void open() {
    client = _FakeTerminalClient();
    session = WebTerminalSession(client: client, tabId: 'tab');
  }

  // A widget test opens its own, whose futures then run in the time it controls.
  setUp(open);

  // Output in between waits for its turn.
  const turn = Duration(milliseconds: 60);
  const grace = Duration(seconds: 4);

  String text() => session.terminal.buffer.getText().trimRight();

  test('replays at the size the Host stated and answers no query', () async {
    // The snapshot ends in a cursor report request that was answered long ago.
    client.snapshot = utf8.encode('history\x1b[6n');
    await session.attach();
    expect(session.phase.value, WebTerminalPhase.ready);
    expect(session.terminal.viewWidth, 40);
    expect(text(), contains('history'));
    expect(client.written, isEmpty);
  });

  test('joins a character split across two output frames', () async {
    await session.attach();
    final bytes = utf8.encode('中文');
    client
      ..emit(bytes.sublist(0, 4))
      ..emit(bytes.sublist(4));
    await Future<void>.delayed(turn);
    expect(text(), contains('中文'));
  });

  test('a replacing snapshot drops what was drawn before', () async {
    client.snapshot = utf8.encode('stale');
    await session.attach();
    client.emit(utf8.encode('fresh'), replaces: true);
    expect(text(), contains('fresh'));
    expect(text(), isNot(contains('stale')));
  });

  test('sends input in the order it was typed', () async {
    await session.attach();
    for (final character in ['a', 'b', '中']) {
      session.terminal.textInput(character);
    }
    await Future<void>.delayed(const Duration(milliseconds: 30));
    expect(client.written.join(), 'ab中');
  });

  test('a rejected write surfaces as a failure', () async {
    await session.attach();
    client.writeError = StateError('gone');
    session.terminal.textInput('a');
    await pumpEventQueue();
    expect(session.phase.value, WebTerminalPhase.failed);
  });

  test('closing during attach releases the Host session', () async {
    client.gate = Completer<void>();
    final attaching = session.attach();
    session.dispose();
    client.gate!.complete();
    await attaching;
    expect(client.detached, ['session']);
  });

  testWidgets('a flood is drawn at most 20 times a second and to its end', (
    tester,
  ) async {
    open();
    await session.attach();
    var draws = 0;
    session.terminal.addListener(() => draws++);
    // One piece each millisecond for a second. Several pieces that are read
    // together are one frame, so only the moments of reading count.
    var moments = 0;
    for (var piece = 0; piece < 1000; piece++) {
      final before = draws;
      client.emit(utf8.encode('$piece\r\n'));
      await tester.pump(const Duration(milliseconds: 1));
      if (draws != before) moments++;
    }
    expect(moments, inInclusiveRange(15, 21));
    client.emit(utf8.encode('the end'));
    await tester.pump(turn);
    expect(text(), endsWith('999\nthe end'));
    session.dispose();
  });

  testWidgets('the first output and the echo of a key are not held back', (
    tester,
  ) async {
    open();
    await session.attach();
    client.emit(utf8.encode('one '));
    expect(text(), 'one');
    client.emit(utf8.encode('two '));
    expect(text(), 'one');
    session.terminal.textInput('x');
    client.emit(utf8.encode('x'));
    expect(text(), 'one two x');
    // An answer to a program is not a key.
    client.emit(utf8.encode('\x1b[6n'));
    await tester.pump(turn);
    client.emit(utf8.encode('y'));
    expect(text(), 'one two x');
    await tester.pump(turn);
    expect(text(), 'one two xy');
    session.dispose();
    await tester.pump(turn);
  });

  testWidgets('a hidden page without timers does not pile output up', (
    tester,
  ) async {
    open();
    await session.attach();
    client
      ..emit(utf8.encode('first'))
      ..emit(List.filled(300 * 1024, 0x61))
      ..emit(utf8.encode('\r\nlast'));
    expect(text(), startsWith('firsta'));
    expect(text(), isNot(contains('last')));
    session.dispose();
  });

  testWidgets('only a terminal that stays hidden is paused', (tester) async {
    open();
    await session.attach();
    session.setVisible(false);
    await tester.pump(const Duration(seconds: 1));
    session.setVisible(true);
    await tester.pump(grace);
    expect(client.pauses, isEmpty);

    session.setVisible(false);
    await tester.pump(grace);
    expect(client.pauses, [true]);
    session.setVisible(true);
    await tester.pump();
    expect(client.pauses, [true, false]);
    session.dispose();
  });

  testWidgets('a terminal opened out of sight is paused as well', (
    tester,
  ) async {
    open();
    session.setVisible(false);
    await tester.pump(grace);
    expect(client.pauses, isEmpty);
    await session.attach();
    await tester.pump(grace);
    expect(client.pauses, [true]);
    session.dispose();
  });

  testWidgets('missed output joins a split character and answers nothing', (
    tester,
  ) async {
    open();
    await session.attach();
    final bytes = utf8.encode('中文');
    client.emit(bytes.sublist(0, 4));
    session.setVisible(false);
    await tester.pump(grace);
    client.onPause = (paused) async {
      client.emit([
        ...bytes.sublist(4),
        ...'\x1b[6n'.codeUnits,
      ], catchesUp: true);
    };
    session.setVisible(true);
    await tester.pump(turn);
    expect(text(), '中文');
    expect(client.written, isEmpty);
    // A program that asks now does get its answer.
    client.emit('\x1b[6n'.codeUnits);
    await tester.pump(turn);
    await tester.pump(turn);
    expect(client.written, ['\x1b[1;5R']);
    session.dispose();
  });

  testWidgets('coming back while the pause is under way resumes after it', (
    tester,
  ) async {
    open();
    await session.attach();
    final pausing = Completer<void>();
    client.onPause = (paused) => paused ? pausing.future : Future.value();
    session.setVisible(false);
    await tester.pump(grace);
    session.setVisible(true);
    await tester.pump();
    expect(client.pauses, [true]);
    pausing.complete();
    await tester.pump();
    expect(client.pauses, [true, false]);
    session.dispose();
  });

  testWidgets('a Host that cannot pause keeps sending', (tester) async {
    open();
    await session.attach();
    client.onPause = (_) async => throw StateError('Unknown request.');
    for (final visible in [false, true, false]) {
      session.setVisible(visible);
      await tester.pump(grace);
    }
    expect(client.pauses, [true]);
    client.emit(utf8.encode('still here'));
    expect(text(), 'still here');
    expect(session.phase.value, WebTerminalPhase.ready);
    session.dispose();
  });

  testWidgets('an unanswered pause is ended, a failed resume is shown', (
    tester,
  ) async {
    open();
    await session.attach();
    client.onPause = (_) async => throw TimeoutException('late');
    session.setVisible(false);
    await tester.pump(grace);
    expect(session.phase.value, WebTerminalPhase.ready);
    session.setVisible(true);
    await tester.pump();
    expect(client.pauses, [true, false]);
    expect(session.phase.value, WebTerminalPhase.failed);
    session.dispose();
  });
}
