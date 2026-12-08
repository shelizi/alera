import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/core.dart';

Terminal terminal() => Terminal(
  maxLines: 40000,
  preserveOrphanCombiningMarks: true,
  reflowWithHiddenCursor: true,
  allowITerm2ClipboardCapture: false,
  allowKittyClipboard: false,
);

Map<String, Object?> roundTrip(Map<String, Object?> value) =>
    jsonDecode(jsonEncode(value)) as Map<String, Object?>;

void equalBuffer(Buffer a, Buffer b) {
  expect(a.exportCheckpointState(), b.exportCheckpointState());
  expect(a.height, b.height);
  for (var r = 0; r < a.height; r++) {
    final x = a.lines[r], y = b.lines[r];
    expect(x.length, y.length);
    expect(x.isWrapped, y.isWrapped);
    for (var c = 0; c < x.length; c++) {
      expect(
        [
          x.getForeground(c),
          x.getBackground(c),
          x.getUnderlineColor(c),
          x.getAttributes(c),
          x.getContent(c),
          x.getCombiningCharacters(c),
        ],
        [
          y.getForeground(c),
          y.getBackground(c),
          y.getUnderlineColor(c),
          y.getAttributes(c),
          y.getContent(c),
          y.getCombiningCharacters(c),
        ],
        reason: 'cell $r,$c',
      );
    }
  }
}

void main() {
  test('portable TUI state restores exact buffers, saved cursor and live input', () {
    final original = terminal()..resize(80, 24);
    addTearDown(original.dispose);
    final history = List.generate(
      1600,
      (i) =>
          '\x1b[38;2;24;180;200mrow-$i 中文e\u0301👋 ${'long ' * (i % 20)}\x1b[0m\r\n',
    ).join();
    original.write(history);
    original.write(
      '\x1b[?25l\x1b[?2004h\x1b[?1h\x1b[?1004h'
      '\x1b[?1000h\x1b[?1006h\x1b[>1u\x1b[>2u'
      '\x1b]2;專案\x07\x1b[3g\x1b[8G\x1bH'
      '\x1b(0q\x1b(B\x1b7'
      '\x1b[?1049h\x1b[2J\x1b[4;12r\x1b[?6h'
      '\x1b[38;5;123m\x1b[2;3Hhello 中文e\u0301\x1b7'
      '\x1b[?2026h\x1b[1;1Hworking\x1b[?2026l',
    );
    final wire = roundTrip(original.exportPortableCheckpoint()!);
    final restored = terminal();
    addTearDown(restored.dispose);
    final replies = <String>[];
    restored.onOutput = replies.add;
    restored.restorePortableCheckpoint(wire);
    expect(replies, isEmpty);
    expect(restored.isUsingAltBuffer, isTrue);
    expect(restored.bracketedPasteMode, isTrue);
    expect(restored.kittyKeyboardMode, original.kittyKeyboardMode);
    equalBuffer(restored.altBuffer, original.altBuffer);
    var before = wire['mainStart'] as int;
    expect(before, greaterThan(1000));
    expect(restored.mainBuffer.height, lessThanOrEqualTo(310));
    while (before > 0) {
      final page = roundTrip(original.exportPortableHistoryPage(before));
      final lines = decodePortableCheckpointRows(page['rows']);
      expect(page['end'], before);
      expect(lines.length, before - (page['start'] as int));
      restored.mainBuffer.lines.replaceWith([
        ...lines,
        ...restored.mainBuffer.lines.toList(),
      ]);
      before = page['start'] as int;
    }
    equalBuffer(restored.mainBuffer, original.mainBuffer);
    final expected = <String>[];
    original.onOutput = expected.add;
    const continuation =
        '\x1b8\x1b[6n\x1b[?u\x1b[<u\x1b[?u'
        '\x1b[?1049l\x1b8\x1b[6n\tZ\x1b[2b\r\nnew 😀';
    restored.write(continuation);
    original.write(continuation);
    expect(replies, expected);
    expect(restored.isUsingAltBuffer, original.isUsingAltBuffer);
    equalBuffer(restored.mainBuffer, original.mainBuffer);
    equalBuffer(restored.altBuffer, original.altBuffer);
    restored.resize(42, 32);
    original.resize(42, 32);
    equalBuffer(restored.mainBuffer, original.mainBuffer);
    expect(
      jsonEncode(restored.exportPortableCheckpoint()),
      jsonEncode(original.exportPortableCheckpoint()),
    );
  });

  test('pending wrap is restored without converting to a clamped cursor', () {
    final original = terminal()
      ..resize(20, 6)
      ..write('x' * 20);
    final restored = terminal();
    addTearDown(original.dispose);
    addTearDown(restored.dispose);
    restored.restorePortableCheckpoint(
      roundTrip(original.exportPortableCheckpoint()!),
    );
    expect(
      restored.buffer.exportCheckpointState(),
      original.buffer.exportCheckpointState(),
    );
    restored.write('z');
    original.write('z');
    equalBuffer(restored.buffer, original.buffer);
  });

  test('unfinished sequences and unsupported dictionaries fail closed', () {
    for (final suffix in [
      '\x1b[3',
      '\x1b[?2026h',
      '\x1b]8;;https://example.org\x1b\\link',
    ]) {
      final t = terminal()..write('text$suffix');
      expect(t.exportPortableCheckpoint(), isNull);
      t.dispose();
    }
  });

  test('bad geometry, mode vector, and oversized cell rows reject', () {
    final t = terminal()..write('hi');
    addTearDown(t.dispose);
    final snapshot = t.exportPortableCheckpoint()!;
    for (final bad in [
      {
        ...snapshot,
        'geometry': [999999, 24, 40000],
      },
      {
        ...snapshot,
        'flags': [true],
      },
      {
        ...snapshot,
        'main': [
          [999999, false, '', []],
        ],
      },
      {...snapshot, 'version': 'other'},
    ]) {
      final receiver = terminal();
      expect(
        () => receiver.restorePortableCheckpoint(bad),
        throwsFormatException,
      );
      receiver.dispose();
    }
  });
}
