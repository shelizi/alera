import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/domain/mobile_terminal_portable_checkpoint.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_lazy_terminal.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/core.dart';

import 'support/portable_terminal_checkpoint_fixture.dart';

void compare(Buffer a, Buffer b) {
  expect(a.height, b.height);
  expect(a.cursorX, b.cursorX);
  expect(a.cursorY, b.cursorY);
  for (var r = 0; r < a.height; r++) {
    final x = a.lines[r], y = b.lines[r];
    expect(x.isWrapped, y.isWrapped);
    for (var c = 0; c < x.length || c < y.length; c++) {
      expect(
        [
          x.getContent(c),
          x.getForeground(c),
          x.getBackground(c),
          x.getAttributes(c),
          x.getUnderlineColor(c),
          x.getCombiningCharacters(c),
        ],
        [
          y.getContent(c),
          y.getForeground(c),
          y.getBackground(c),
          y.getAttributes(c),
          y.getUnderlineColor(c),
          y.getCombiningCharacters(c),
        ],
        reason: 'cell $r,$c',
      );
    }
  }
}

void main() {
  test('portable history loads independently after alt-screen exit and preserves live output', () async {
    final fixture = PortableCheckpointFixture();
    addTearDown(fixture.dispose);
    final history = await MobileTerminalPortableHistory.open(
      fixture.envelope,
      cols: 80,
      rows: 24,
      outputCursor: fixture.outputCursor,
      read: (id, before) async {
        expect(id, 'window-1');
        return fixture.page(before);
      },
    );
    final t = MobileLazyTerminal()
      ..restorePortableCheckpoint(history.takeInitialState())
      ..attachRemoteHistory(history);
    addTearDown(t.dispose);
    expect(fixture.requests, 0);
    expect(t.isUsingAltBuffer, isTrue);
    expect(t.hasRemoteHistory, isTrue);
    compare(t.altBuffer, fixture.reference.altBuffer);
    // Freeze the host recording for subsequent independent page reads.
    final reference = checkpointTerminal()
      ..resize(80, 24)
      ..write(fixture.recording);
    addTearDown(reference.dispose);
    final replies = <String>[], expected = <String>[];
    t.onOutput = replies.add;
    reference.onOutput = expected.add;
    const live = '\x1b8\x1b[6n\x1b[?u\x1b[?1049l\r\nLIVE 中文';
    t.write(live);
    reference.write(live);
    expect(replies, expected);
    t.resize(42, 32);
    reference.resize(42, 32);
    final page = await t.fetchRemoteEarlier();
    expect(fixture.requests, 1);
    expect(t.applyRemoteEarlier(page!), greaterThan(0));
    t.resize(60, 28);
    reference.resize(60, 28);
    await t.hydrateRemoteHistory();
    expect(t.hasRemoteHistory, isFalse);
    compare(t.mainBuffer, reference.mainBuffer);
  });

  test(
    'portable reply rejects invalid geometry, cursor, and bounded inflation',
    () async {
      final fixture = PortableCheckpointFixture();
      addTearDown(fixture.dispose);
      Future<MobileTerminalPortableHistory> open(Map<String, Object?> data) =>
          MobileTerminalPortableHistory.open(
            data,
            cols: 80,
            rows: 24,
            outputCursor: fixture.outputCursor,
            read: (_, _) async => throw StateError('unexpected'),
          );
      await expectLater(
        open({...fixture.envelope, 'frame': '!!!!'}),
        throwsA(anything),
      );
      await expectLater(
        open({...fixture.envelope, 'mainStart': fixture.before + 1}),
        throwsFormatException,
      );
      final bomb = base64.encode(zlib.encode(Uint8List(8 * 1024 * 1024 + 1)));
      await expectLater(
        open({...fixture.envelope, 'frame': bomb}),
        throwsFormatException,
      );
    },
  );
}
