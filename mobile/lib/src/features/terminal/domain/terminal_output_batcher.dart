import 'dart:async';
import 'dart:collection';

import 'package:alera_mobile/src/features/terminal/domain/terminal_restore_progress.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_restore_parse_budget.dart';
import 'package:flutter/scheduler.dart';

/// Coalesces terminal output into one write per frame.
///
/// Without this every PTY chunk hits the emulator immediately, so a noisy
/// build parses and repaints many times inside a single frame. That is the
/// cost the desktop app removed; on a phone there is even less headroom.
///
/// Chunks are kept whole in a queue rather than concatenated into one growing
/// buffer: a single buffer forces a full copy plus a substring on every drain,
/// which makes draining a backlog quadratic in its size.
class TerminalOutputBatcher {
  TerminalOutputBatcher({
    required this.write,
    this.onRestoreProgress,
    this.maxCharsPerFrame = _defaultMaxCharsPerFrame,
    this.maxPendingChars = _defaultMaxPendingChars,
    this.minFlushInterval = _defaultMinFlushInterval,
    this.scheduleFrame,
    bool adaptiveRestoreBudget = true,
    this.measureRestoreWrite,
  }) : assert(maxCharsPerFrame >= 2),
       _restoreBudget = adaptiveRestoreBudget
           ? TerminalRestoreParseBudget(maxChars: maxCharsPerFrame)
           : null;

  final void Function(String text) write;
  final int maxCharsPerFrame;
  final int maxPendingChars;
  final Duration minFlushInterval;

  static const int _defaultMaxCharsPerFrame = 64 * 1024;
  static const int _defaultMaxPendingChars = 512 * 1024;
  static const Duration _defaultMinFlushInterval = Duration(milliseconds: 33);

  /// Reports how far a restored snapshot has been written, and null once it is
  /// fully in. The surface covers the emulator until then, because a restore
  /// spans many frames and watching history scroll past reads as a bug.
  final void Function(TerminalRestoreProgress? progress)? onRestoreProgress;

  /// Injected only by tests, which capture and drive frame requests by hand.
  final void Function(void Function() callback)? scheduleFrame;

  /// Test seam for deterministic parse-cost samples. Production measures the
  /// synchronous historical write, including any emulator-side work.
  final Duration Function(void Function() write)? measureRestoreWrite;
  final TerminalRestoreParseBudget? _restoreBudget;
  final Stopwatch _restoreWriteClock = Stopwatch();

  int get debugRestoreFrameBudget => _restoreBudget?.chars ?? maxCharsPerFrame;

  final Queue<_PendingOutputChunk> _pending = Queue<_PendingOutputChunk>();
  final Stopwatch _sinceFlushRequest = Stopwatch();
  int _pendingChars = 0;
  int _pendingLiveChars = 0;
  int _restoreTotalChars = 0;
  int _restoreWrittenChars = 0;
  bool _decodingSnapshot = false;
  bool _flushScheduled = false;
  bool _disposed = false;
  bool _droppedLiveOutput = false;
  Timer? _flushTimer;

  int get pendingChars => _pendingChars;

  /// A replay cache must never claim a prefix containing dropped live output.
  bool get droppedLiveOutput => _droppedLiveOutput;

  bool get debugRestoring => _decodingSnapshot || _restoreTotalChars > 0;

  /// Test-only evidence that a partial drain advances inside the original
  /// string instead of allocating a fresh tail after every frame.
  Object? get debugPendingHeadStorage =>
      _pending.isEmpty ? null : _pending.first.text;

  int get debugPendingHeadOffset => _pending.isEmpty ? 0 : _pending.first.head;

  bool get debugFlushDeferred => _flushTimer != null;

  /// Queues live output. Oldest output is dropped past the backlog cap, since
  /// a runaway process must not grow memory without bound and what the user is
  /// looking at is the newest output.
  void add(String text) => _enqueue(text, source: .live);

  /// Queues a restored snapshot, which is a bounded one-shot payload and so is
  /// exempt from the cap that exists to contain a live process.
  void addSnapshot(String text) {
    if (_disposed || text.isEmpty) {
      return;
    }
    _restoreTotalChars += text.length;
    if (!_decodingSnapshot) _publishRestoreProgress();
    _enqueue(text, source: .restore);
  }

  /// Hold the local UTF-8 suffix and bounded live output until the stable
  /// historical prefix is decoded. No output can overtake that prefix.
  void beginSnapshotDecode(int byteCount) {
    if (_disposed) return;
    assert(_pending.isEmpty && !debugRestoring);
    _decodingSnapshot = true;
    onRestoreProgress?.call(
      TerminalRestoreProgress(writtenChars: 0, totalChars: byteCount),
    );
  }

  /// The local decoder may already have queued the trailing historical
  /// scalar(s). Prepend the worker's prefix, rather than replacing them.
  void finishSnapshotDecode(String text) {
    if (_disposed || !_decodingSnapshot) return;
    _decodingSnapshot = false;
    if (text.isNotEmpty) {
      _restoreTotalChars += text.length;
      _pending.addFirst(_PendingOutputChunk(text, .restore));
      _pendingChars += text.length;
    }
    if (_restoreTotalChars > 0) {
      _publishRestoreProgress();
    } else {
      onRestoreProgress?.call(null);
    }
    if (_pending.isNotEmpty) _schedule();
  }

  void _enqueue(String text, {required _OutputSource source}) {
    if (_disposed || text.isEmpty) {
      return;
    }
    _pending.add(_PendingOutputChunk(text, source));
    _pendingChars += text.length;
    if (source == _OutputSource.live) {
      _pendingLiveChars += text.length;
      _trimLiveBacklog();
    }
    _schedule();
  }

  void _trimLiveBacklog() {
    while (_pendingLiveChars > maxPendingChars) {
      _droppedLiveOutput = true;
      final chunk = _pending.firstWhere(
        (candidate) => candidate.source == _OutputSource.live,
      );
      final excess = _pendingLiveChars - maxPendingChars;
      final trim = excess < chunk.remaining ? excess : chunk.remaining;
      final target = _headTrimStart(chunk.text, chunk.head + trim);
      final dropped = target - chunk.head;
      if (dropped == chunk.remaining) {
        _consume(chunk, dropped);
        continue;
      }
      _pendingChars -= dropped;
      _pendingLiveChars -= dropped;
      // This copy is intentional and happens only when output is discarded:
      // retaining a single oversized source string would defeat the RAM cap.
      chunk
        ..text = chunk.text.substring(target)
        ..head = 0;
    }
  }

  void _schedule() {
    if (_flushScheduled || _disposed || _decodingSnapshot) {
      return;
    }
    // History is already bounded by the Host and the per-frame work limit.
    // Drain on consecutive display frames rather than adding the live
    // output cadence floor to every chunk of a restore. No extra PTY
    // attachment, memory retention or larger frame budget is necessary.
    if (_pending.first.source == _OutputSource.restore) {
      _requestFrame();
      return;
    }
    // History is already bounded by the Host and the per-frame work limit.
    // Drain on consecutive display frames rather than adding the live
    // output cadence floor to every chunk of a restore. No extra PTY
    // attachment, memory retention or larger frame budget is necessary.
    if (_pending.first.source == _OutputSource.restore) {
      _requestFrame();
      return;
    }
    final sinceLastRequest = _sinceFlushRequest.isRunning
        ? _sinceFlushRequest.elapsed
        : minFlushInterval;
    if (sinceLastRequest >= minFlushInterval) {
      _requestFrame();
      return;
    }
    _flushScheduled = true;
    _flushTimer = Timer(minFlushInterval - sinceLastRequest, () {
      _flushTimer = null;
      _flushScheduled = false;
      if (!_disposed) {
        _requestFrame();
      }
    });
  }

  void _requestFrame() {
    _flushScheduled = true;
    _sinceFlushRequest
      ..reset()
      ..start();
    final testScheduler = scheduleFrame;
    if (testScheduler != null) {
      testScheduler(flushFrame);
      return;
    }
    SchedulerBinding.instance.scheduleFrameCallback((_) => flushFrame());
    SchedulerBinding.instance.ensureVisualUpdate();
  }

  /// Writes at most one frame's worth, splitting only the chunk that straddles
  /// the budget so the rest stays untouched.
  void flushFrame() {
    _flushTimer?.cancel();
    _flushTimer = null;
    _flushScheduled = false;
    if (_disposed || _decodingSnapshot || _pending.isEmpty) {
      return;
    }
    // Avoid a StringBuffer allocation/copy on the common single-chunk
    // snapshot path. Only concatenate when several chunks share one write.
    String? firstPart;
    StringBuffer? combined;
    void append(String part) {
      if (firstPart == null) {
        firstPart = part;
      } else {
        (combined ??= StringBuffer(firstPart!)).write(part);
      }
    }

    // A replay is not a live PTY request. Never mix historical and live
    // commands in one emulator write, even when both fit the frame budget.
    final source = _pending.first.source;
    final budget = source == _OutputSource.restore
        ? debugRestoreFrameBudget
        : maxCharsPerFrame;
    var written = 0;
    var restoreWritten = 0;
    while (_pending.isNotEmpty &&
        _pending.first.source == source &&
        written < budget) {
      final chunk = _pending.first;
      final remaining = budget - written;
      if (chunk.remaining <= remaining) {
        final available = chunk.remaining;
        append(chunk.remainingText);
        final restore = chunk.source == _OutputSource.restore;
        _consume(chunk, available);
        written += available;
        if (restore) {
          restoreWritten += available;
        }
        continue;
      }
      final cutoff = _chunkCutoff(chunk.text, chunk.head + remaining);
      if (cutoff <= chunk.head) {
        break;
      }
      final consumed = cutoff - chunk.head;
      append(chunk.text.substring(chunk.head, cutoff));
      final restore = chunk.source == _OutputSource.restore;
      _consume(chunk, consumed);
      written += consumed;
      if (restore) {
        restoreWritten += consumed;
      }
    }
    if (written > 0) {
      final text = combined?.toString() ?? firstPart!;
      final adaptive = source == _OutputSource.restore ? _restoreBudget : null;
      if (adaptive == null) {
        write(text);
      } else {
        final measure = measureRestoreWrite;
        final Duration elapsed;
        if (measure != null) {
          elapsed = measure(() => write(text));
        } else {
          _restoreWriteClock
            ..reset()
            ..start();
          write(text);
          _restoreWriteClock.stop();
          elapsed = _restoreWriteClock.elapsed;
        }
        adaptive.record(written: written, elapsed: elapsed);
      }
    }
    _advanceRestore(restoreWritten);
    if (_pending.isNotEmpty) {
      _schedule();
    }
  }

  void _advanceRestore(int chars) {
    if (_restoreTotalChars <= 0) {
      return;
    }
    _restoreWrittenChars += chars;
    // Anything still queued behind the restore is live output that arrived
    // while it drained, so the cover comes down as soon as the history is in.
    if (_restoreWrittenChars >= _restoreTotalChars) {
      _restoreTotalChars = 0;
      _restoreWrittenChars = 0;
      onRestoreProgress?.call(null);
      return;
    }
    _publishRestoreProgress();
  }

  void _publishRestoreProgress() {
    onRestoreProgress?.call(
      TerminalRestoreProgress(
        writtenChars: _restoreWrittenChars,
        totalChars: _restoreTotalChars,
      ),
    );
  }

  void dispose() {
    _disposed = true;
    _flushTimer?.cancel();
    _flushTimer = null;
    _sinceFlushRequest.stop();
    _pending.clear();
    _pendingChars = 0;
    _pendingLiveChars = 0;
    // A batcher discarded mid-restore has to take its own cover down: nothing
    // else clears it, and the emulator it belonged to is already gone.
    final restoring = debugRestoring;
    _decodingSnapshot = false;
    _restoreTotalChars = 0;
    _restoreWrittenChars = 0;
    if (restoring) {
      onRestoreProgress?.call(null);
    }
  }

  void _consume(_PendingOutputChunk chunk, int count) {
    chunk.head += count;
    _pendingChars -= count;
    if (chunk.source == _OutputSource.live) {
      _pendingLiveChars -= count;
    }
    if (chunk.remaining == 0) {
      if (identical(_pending.first, chunk)) {
        _pending.removeFirst();
      } else {
        _pending.remove(chunk);
      }
    }
  }
}

enum _OutputSource { live, restore }

class _PendingOutputChunk(var String text, final _OutputSource source) {
  int head = 0;

  int get remaining => text.length - head;
  String get remainingText => head == 0 ? text : text.substring(head);
}

/// Never cuts between a surrogate pair, which would corrupt the code point.
int _chunkCutoff(String value, int limit) {
  if (value.length <= limit) {
    return value.length;
  }
  final codeUnit = value.codeUnitAt(limit);
  if (codeUnit >= 0xDC00 && codeUnit <= 0xDFFF) {
    return limit - 1;
  }
  return limit;
}

int _headTrimStart(String value, int start) {
  if (start <= 0) {
    return 0;
  }
  if (start >= value.length) {
    return value.length;
  }
  final codeUnit = value.codeUnitAt(start);
  if (codeUnit >= 0xDC00 && codeUnit <= 0xDFFF) {
    return start + 1;
  }
  return start;
}
