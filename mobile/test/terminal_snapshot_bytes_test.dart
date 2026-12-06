import 'dart:convert';
import 'dart:math';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/domain/terminal_snapshot_bytes.dart';
import 'package:crypto/crypto.dart';
import 'package:flutter/foundation.dart' show debugPrintSynchronously;
import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'immutable chunks preserve exact bytes and independent slice bounds',
    () {
      final input = Uint8List.fromList([1, 2, 3, 4]);
      final prefix = TerminalSnapshotBytes.copyOf(input);
      input[0] = 99;
      final tail = Uint8List.fromList([5, 6, 7]);
      final full = prefix.append(tail);
      tail[0] = 99;
      expect(full, [1, 2, 3, 4, 5, 6, 7]);
      expect(full.debugSharedPrefixBytes(prefix), 4);
      expect(full.append([]), same(full));
      expect(TerminalSnapshotBytes.copyOf(full), same(full));
      expect(full.slice(4).debugChunkCount, 1);
      expect(full.slice(4), [5, 6, 7]);
      expect(full.slice(2, 6), [3, 4, 5, 6]);
      expect(full.slice(0, 0), isEmpty);
      expect(full.slice(7), isEmpty);
      expect(full.slice(0), same(full));
      expect(() => full[0] = 9, throwsUnsupportedError);
      expect(() => full.length = 1, throwsUnsupportedError);
      expect(() => full.contiguousBytes()[0] = 8, throwsUnsupportedError);
      final copy = full.sublist(1, 5);
      copy[0] = 42;
      expect(full[1], 2);
      expect(() => full.slice(-1), throwsRangeError);
      expect(() => full[7], throwsRangeError);
    },
  );

  test(
    'prefix comparison checks every non-shared byte across chunk layouts',
    () {
      final random = Random(6254);
      final bytes = List.generate(4096, (_) => random.nextInt(256));
      for (var i = 0; i < 100; i++) {
        final split = 1 + random.nextInt(bytes.length - 1);
        final otherSplit = 1 + random.nextInt(bytes.length - 1);
        final a = TerminalSnapshotBytes.copyOf(bytes.sublist(0, split))
            .append(bytes.sublist(split));
        final b = TerminalSnapshotBytes.copyOf(bytes.sublist(0, otherSplit))
            .append(bytes.sublist(otherSplit));
        final n = random.nextInt(bytes.length + 1);
        expect(a.slice(0, n).isPrefixOf(b), isTrue);
        expect(a.isPrefixOf(b), isTrue);
        expect(a.isPrefixOf(b.slice(0, n)), n == bytes.length);
        final changed = List<int>.of(bytes);
        changed[split] ^= 1;
        expect(a.isPrefixOf(TerminalSnapshotBytes.copyOf(changed)), isFalse);
        expect(a.isPrefixOf(changed), isFalse);
      }
    },
  );

  test('compaction bounds chunk count without changing the digest', () async {
    var bytes = TerminalSnapshotBytes.copyOf([0]);
    final expected = <int>[0];
    for (var i = 1; i <= 100; i++) {
      expected.add(i);
      bytes = bytes.append([i]);
      expect(
        bytes.debugChunkCount,
        lessThanOrEqualTo(TerminalSnapshotBytes.maxChunks),
      );
    }
    expect(bytes, expected);
    expect(await bytes.digest(), sha256.convert(expected).toString());
    final cached = bytes.digest();
    expect(bytes.digest(), same(cached));
  });

  test('large segmented proof uses standard SHA-256 and shares original chunks', () async {
    final raw = Uint8List(1024 * 1024)..fillRange(0, 1024 * 1024, 0x61);
    final prefix = TerminalSnapshotBytes.copyOf(raw);
    final suffix = utf8.encode('hello 中文😀');
    final full = prefix.append(suffix);
    final expected = (Uint8List(raw.length + suffix.length)
      ..setAll(0, raw)
      ..setAll(raw.length, suffix));
    final future = full.digest();
    expect(full.digest(), same(future));
    expect(await future, sha256.convert(expected).toString());
    expect(await prefix.digest(), sha256.convert(raw).toString());
    expect(full.debugSharedPrefixBytes(prefix), raw.length);
    expect(full.slice(raw.length), suffix);
    expect(prefix.isPrefixOf(full), isTrue);
    expect(await full.digest(), await future);
    // Diagnostic only, to avoid timing assertions on busy CI machines.
    const repeats = 100;
    final old = Stopwatch()..start();
    for (var i = 0; i < repeats; i++) {
      final merged = Uint8List(raw.length + suffix.length)
        ..setAll(0, raw)
        ..setAll(raw.length, suffix);
      expect(merged.last, suffix.last);
    }
    old.stop();
    final segmented = Stopwatch()..start();
    for (var i = 0; i < repeats; i++) {
      final merged = prefix.append(suffix);
      expect(merged.last, suffix.last);
      expect(merged.debugSharedPrefixBytes(prefix), raw.length);
    }
    segmented.stop();
    debugPrintSynchronously(
      'TRANSPORT_SNAPSHOT_BENCH repeats=$repeats prefix_bytes=${raw.length} '
      'suffix_bytes=${suffix.length} old_rebuild_us=${old.elapsedMicroseconds} '
      'segmented_append_us=${segmented.elapsedMicroseconds}',
    );
  });
}
