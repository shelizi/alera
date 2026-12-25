import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/web_terminal_session.dart';
import 'package:flutter_test/flutter_test.dart';

class _FakeTerminalClient extends Fake implements MobileTerminalClient {
  final output = StreamController<MobileTerminalOutputEvent>.broadcast(
    sync: true,
  );
  final written = <String>[];
  final detached = <String>[];
  List<int> snapshot = const [];
  Completer<void>? gate;
  Object? writeError;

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

  void emit(List<int> bytes, {bool replaces = false}) => output.add(
    MobileTerminalOutputEvent(
      'session',
      Uint8List.fromList(bytes),
      replacesScrollback: replaces,
      snapshotCols: replaces ? 40 : null,
      snapshotRows: replaces ? 10 : null,
    ),
  );
}

void main() {
  late _FakeTerminalClient client;
  late WebTerminalSession session;

  setUp(() {
    client = _FakeTerminalClient();
    session = WebTerminalSession(client: client, tabId: 'tab');
  });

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
}
