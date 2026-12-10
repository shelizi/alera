import 'dart:collection';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:flutter/foundation.dart' show compute;

/// Immutable bounded-chunk byte sequence shared by transport and UI caches.
/// The wire protocol still describes the exact concatenation with SHA-256.
/// Neither append nor prefix comparison needs a contiguous history allocation.
final class TerminalSnapshotBytes extends ListBase<int> {
  TerminalSnapshotBytes._(this._chunks, this._length);

  static const maxChunks = 16;
  static const workerThreshold = 256 * 1024;
  final List<Uint8List> _chunks;
  final int _length;
  Future<String>? _digest;

  factory TerminalSnapshotBytes.copyOf(List<int> bytes) {
    if (bytes is TerminalSnapshotBytes) return bytes;
    return TerminalSnapshotBytes._(
      bytes.isEmpty
          ? const []
          : [Uint8List.fromList(bytes).asUnmodifiableView()],
      bytes.length,
    );
  }

  @override
  int get length => _length;

  @override
  set length(int value) => throw UnsupportedError('Immutable snapshot');

  @override
  int operator [](int index) {
    RangeError.checkValidIndex(index, this);
    for (final chunk in _chunks) {
      if (index < chunk.length) return chunk[index];
      index -= chunk.length;
    }
    throw StateError('Invalid snapshot chunk index');
  }

  @override
  void operator []=(int index, int value) =>
      throw UnsupportedError('Immutable snapshot');

  TerminalSnapshotBytes append(List<int> bytes) {
    if (bytes.isEmpty) return this;
    final suffix = TerminalSnapshotBytes.copyOf(bytes);
    final total = length + suffix.length;
    if (_chunks.length + suffix._chunks.length <= maxChunks) {
      return TerminalSnapshotBytes._([..._chunks, ...suffix._chunks], total);
    }
    final compact = Uint8List(total);
    var offset = 0;
    for (final chunk in [..._chunks, ...suffix._chunks]) {
      compact.setAll(offset, chunk);
      offset += chunk.length;
    }
    return TerminalSnapshotBytes._([compact.asUnmodifiableView()], total);
  }

  /// Share whole chunks; copy only partially selected chunks so a tiny
  /// suffix never pins an otherwise unused multi-MiB backing allocation.
  TerminalSnapshotBytes slice(int start, [int? end]) {
    final stop = RangeError.checkValidRange(start, end, length);
    if (start == 0 && stop == length) return this;
    final result = <Uint8List>[];
    var offset = 0;
    for (final chunk in _chunks) {
      final next = offset + chunk.length;
      if (next > start && offset < stop) {
        final from = start > offset ? start - offset : 0;
        final to = stop < next ? stop - offset : chunk.length;
        if (from < to) {
          result.add(
            from == 0 && to == chunk.length
                ? chunk
                : chunk.sublist(from, to).asUnmodifiableView(),
          );
        }
      }
      offset = next;
      if (offset >= stop) break;
    }
    return TerminalSnapshotBytes._(result, stop - start);
  }

  /// Materialize only when a consumer must decode the selected byte range.
  /// A one-chunk snapshot never allocates again.
  Uint8List contiguousBytes() {
    if (_chunks.length == 1) return _chunks.single;
    final bytes = Uint8List(length);
    var offset = 0;
    for (final chunk in _chunks) {
      bytes.setAll(offset, chunk);
      offset += chunk.length;
    }
    return bytes.asUnmodifiableView();
  }

  @override
  Uint8List sublist(int start, [int? end]) =>
      Uint8List.fromList(slice(start, end).contiguousBytes());

  /// Exact prefix check. Aligned immutable shared chunks are already equal;
  /// compare all other bytes, even across differently partitioned histories.
  bool isPrefixOf(List<int> bytes) {
    if (bytes.length < length) return false;
    if (identical(this, bytes) || isEmpty) return true;
    if (bytes is! TerminalSnapshotBytes) {
      var offset = 0;
      for (final chunk in _chunks) {
        for (var i = 0; i < chunk.length; i++) {
          if (chunk[i] != bytes[offset + i]) return false;
        }
        offset += chunk.length;
      }
      return true;
    }
    var targetChunk = 0;
    var targetOffset = 0;
    for (final chunk in _chunks) {
      var pos = 0;
      while (pos < chunk.length) {
        final other = bytes._chunks[targetChunk];
        final remaining = chunk.length - pos;
        final available = other.length - targetOffset;
        final count = remaining < available ? remaining : available;
        if (!identical(chunk, other) || pos != targetOffset) {
          for (var i = 0; i < count; i++) {
            if (chunk[pos + i] != other[targetOffset + i]) return false;
          }
        }
        pos += count;
        targetOffset += count;
        if (targetOffset == other.length) {
          targetChunk++;
          targetOffset = 0;
        }
      }
    }
    return true;
  }

  /// Memoized standard SHA-256 of the exact byte sequence. An extended
  /// snapshot needs a new digest (a finalized SHA-256 cannot be extended).
  /// Stream existing chunks without first allocating a contiguous buffer.
  Future<String> digest() => _digest ??= _computeDigest();

  Future<String> _computeDigest() async {
    if (length >= workerThreshold) {
      try {
        return await compute(
          _digestChunks,
          _chunks,
          debugLabel: 'terminal-snapshot-sha256',
        );
      } on Object {
        // Worker creation can fail under resource pressure. Preserve wire
        // correctness with the same standard digest on the local isolate.
      }
    }
    return _digestChunks(_chunks);
  }

  /// Diagnostic count for cache accounting and tests.
  int get debugChunkCount => _chunks.length;

  /// Diagnostic count of shared byte chunks, without inspecting their data.
  int debugSharedPrefixBytes(TerminalSnapshotBytes other) {
    var count = 0;
    for (var i = 0; i < _chunks.length && i < other._chunks.length; i++) {
      if (!identical(_chunks[i], other._chunks[i])) break;
      count += _chunks[i].length;
    }
    return count;
  }
}

String _digestChunks(List<Uint8List> chunks) {
  final result = _DigestResult();
  final sink = sha256.startChunkedConversion(result);
  for (final chunk in chunks) {
    sink.add(chunk);
  }
  sink.close();
  return result.value!.toString();
}

class _DigestResult implements Sink<Digest> {
  Digest? value;
  @override
  void add(Digest data) => value = data;
  @override
  void close() {}
}
