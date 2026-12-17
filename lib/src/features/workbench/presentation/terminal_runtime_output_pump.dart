part of 'terminal_runtime.dart';

/// Callbacks the handle supplies so [_TerminalSessionOutputPump] can write
/// terminal data and advance synchronization state without a back-reference
/// to the full handle.
abstract interface class _TerminalSessionOutputHost {
  bool get isDisposed;
  bool get isOutputVisible;
  int get outputRefreshFps;

  /// Applies one ordered output chunk.
  ///
  /// Returning null means the chunk was applied synchronously. A future keeps
  /// this pump from dispatching another chunk until the asynchronous emulator
  /// update has completed.
  /// Replay and synthetic control writes must not deliver parser-generated
  /// input or clipboard effects to the current process.
  Future<Duration>? writeToTerminal(String data, {required bool replaying});
  void advanceRestore(int chars);
  void advancePointerInputCatchUp(int chars);
}

/// Owns the output pipeline and drives all queuing, overflow protection,
/// scheduling, and draining for one terminal session.
///
/// Extracted from the free functions in terminal_runtime_output_batching.dart
/// so the handle no longer owns raw pipeline state or batching policy.
class _TerminalSessionOutputPump {
  _TerminalSessionOutputPump(this._host);

  final _TerminalSessionOutputHost _host;
  final _TerminalOutputPipeline pipeline = _TerminalOutputPipeline();
  bool _hiddenCatchUpScheduled = false;
  int? _writeInFlightGeneration;
  int _interactiveInputGeneration = 0;
  int _servedInteractiveInputGeneration = 0;

  bool get _writeInFlight => _writeInFlightGeneration != null;
  bool get _interactiveFlushRequested =>
      _servedInteractiveInputGeneration != _interactiveInputGeneration;
  int _writeGeneration = 0;
  // Start conservatively before this session has any parse-time samples.
  // Local profiling of ANSI/TUI-heavy output measured ~25 ms at 64 KiB,
  // ~13 ms at 32 KiB, and ~6.7 ms at 16 KiB. Plain/normal ANSI output is
  // cheap and will quickly grow back toward the 64 KiB ceiling.
  int _adaptiveChunkBudget = _terminalOutputInitialAdaptiveCharsPerFrame;

  void capAdaptiveBudgetForReveal() {
    if (_adaptiveChunkBudget > _terminalOutputInitialAdaptiveCharsPerFrame) {
      _adaptiveChunkBudget = _terminalOutputInitialAdaptiveCharsPerFrame;
    }
  }

  /// Promotes the next visible live-output flush to the next frame.
  ///
  /// Sustained terminal output intentionally runs at a lower cadence to avoid
  /// spending a large share of a CPU core on rendering. That cadence should
  /// not make a keyboard echo feel sluggish, though: if input arrives while a
  /// configured cadence timer is pending, replace that timer with the next
  /// vsync.
  ///
  /// Generations make this safe when input races an asynchronous parser-worker
  /// apply. A write that was already in flight before the input cannot consume
  /// the newly requested low-latency flush.
  void markInteractiveInput() {
    if (_host.isDisposed) {
      return;
    }
    _interactiveInputGeneration += 1;
    if (_writeInFlight || !_host.isOutputVisible || pipeline.pending.isEmpty) {
      return;
    }
    _scheduleUrgentVisibleFlush();
  }

  void outputRefreshFpsChanged() {
    if (_host.isDisposed || pipeline.flushTimer == null) {
      return;
    }
    pipeline.cancelDeferredFlush();
    if (_host.isOutputVisible && pipeline.pending.isNotEmpty) {
      scheduleFlush();
    }
  }

  void queue(
    String data, {
    _TerminalOutputSource source = _TerminalOutputSource.live,
  }) {
    if (data.isEmpty || _host.isDisposed) {
      return;
    }
    if (source == _TerminalOutputSource.live &&
        pipeline.pending.isEmpty &&
        pipeline.sinceFlushRequest.isRunning &&
        pipeline.sinceFlushRequest.elapsed >=
            _terminalOutputAdaptiveIdleResetInterval) {
      // A learned 64 KiB budget is safe only while the workload stays similar.
      // After a quiet gap the next burst may be a full-screen TUI, where local
      // profiling measured a ~25 ms first parse at 64 KiB versus ~6-7 ms at
      // 16 KiB. Start the new burst conservatively and learn upward again.
      capAdaptiveBudgetForReveal();
    }
    pipeline.add(_TerminalOutputSegment(data, source));
    if (source == _TerminalOutputSource.live &&
        pipeline.liveLength > _terminalOutputMaxPendingChars) {
      if (_host.isOutputVisible) {
        // A visible burst should not pay a parse budget inside every host
        // output callback. Promote normal overflow to the next frame instead;
        // this bounds parser work to the render cadence while keeping the
        // application responsive. Only the much higher hard-water mark keeps
        // one bounded synchronous drain as a local-memory safety valve.
        if (pipeline.liveLength > _terminalOutputVisibleHardPendingChars) {
          _drainChunk(adaptBudget: true);
        }
        _scheduleUrgentVisibleFlush();
        return;
      }
      // Never discard terminal output just to protect the UI queue, but also
      // never parse a full 1 MiB backlog synchronously on the Flutter UI
      // isolate. Restore, control, and live segments stay ordered in the same
      // queue, so a partial snapshot can safely continue across these chunks;
      // its overlay and pointer suspension are released only as restore bytes
      // are actually consumed. Consume one adaptive budget now, then yield
      // between additional hidden catch-up chunks.
      _drainChunk(adaptBudget: true);
      if (!_host.isOutputVisible &&
          pipeline.liveLength > _terminalOutputHiddenCatchUpTargetChars) {
        _scheduleHiddenCatchUp();
      } else {
        scheduleFlush();
      }
      return;
    }
    if (source == _TerminalOutputSource.live &&
        _interactiveFlushRequested &&
        _host.isOutputVisible) {
      _scheduleUrgentVisibleFlush();
      return;
    }
    scheduleFlush();
  }

  void _scheduleUrgentVisibleFlush() {
    if (_writeInFlight || _host.isDisposed || !_host.isOutputVisible) {
      return;
    }
    // Replace a 50 ms cadence timer with the next vsync. A frame callback that
    // is already queued owns `flushScheduled` without a timer, so it is already
    // as urgent as we can make it and must not be duplicated.
    if (pipeline.flushTimer != null) {
      pipeline.cancelDeferredFlush();
    }
    if (pipeline.flushScheduled) {
      return;
    }
    _requestFrame();
  }

  void _scheduleHiddenCatchUp() {
    if (_writeInFlight ||
        _hiddenCatchUpScheduled ||
        _host.isDisposed ||
        _host.isOutputVisible) {
      return;
    }
    _hiddenCatchUpScheduled = true;
    Timer.run(() {
      _hiddenCatchUpScheduled = false;
      if (_host.isDisposed || _host.isOutputVisible) {
        return;
      }
      if (pipeline.liveLength <= _terminalOutputHiddenCatchUpTargetChars) {
        return;
      }
      _drainChunk(adaptBudget: true);
      if (pipeline.liveLength > _terminalOutputHiddenCatchUpTargetChars) {
        _scheduleHiddenCatchUp();
      }
    });
  }

  void scheduleFlush() {
    // A hidden terminal keeps a bounded accumulation window without paying
    // frame time for it. Once live output crosses the 1 MiB high-water mark,
    // queue() yields through catch-up chunks down to a smaller low-water mark;
    // the final partial window is drained when the terminal becomes visible.
    if (_writeInFlight ||
        pipeline.flushScheduled ||
        _host.isDisposed ||
        !_host.isOutputVisible) {
      return;
    }
    final clock = pipeline.sinceFlushRequest;
    final minFlushInterval = _terminalOutputFlushIntervalForFps(
      _host.outputRefreshFps,
    );
    // An unstarted clock means nothing has been flushed yet, so the first
    // chunk goes out on the next frame rather than waiting for a cadence it
    // has not used up.
    final sinceLastFlush = clock.isRunning ? clock.elapsed : minFlushInterval;
    if (sinceLastFlush >= minFlushInterval) {
      _requestFrame();
      return;
    }
    pipeline.flushScheduled = true;
    pipeline.flushTimer = Timer(minFlushInterval - sinceLastFlush, () {
      pipeline.flushTimer = null;
      pipeline.flushScheduled = false;
      if (_host.isDisposed || !_host.isOutputVisible) {
        return;
      }
      _requestFrame();
    });
  }

  void _requestFrame() {
    pipeline.flushScheduled = true;
    // The cadence is measured from here rather than from the flush that
    // follows, because the frame callback lands up to a vsync later: charging
    // that wait to the next interval as well would pace the terminal at 20 Hz,
    // not 30.
    pipeline.restartFlushClock();
    SchedulerBinding.instance.scheduleFrameCallback((_) {
      flushFrame();
    });
    SchedulerBinding.instance.ensureVisualUpdate();
  }

  void flushFrame({bool force = false}) {
    pipeline.flushScheduled = false;
    pipeline.flushCount += 1;
    if (_host.isDisposed) {
      clearPending();
      return;
    }
    if (!force && !_host.isOutputVisible) {
      return;
    }
    if (_writeInFlight) {
      return;
    }
    _drainChunk(adaptBudget: !force);
    if (pipeline.pending.isNotEmpty) {
      if (!force &&
          _host.isOutputVisible &&
          pipeline.liveLength > _terminalOutputMaxPendingChars) {
        _scheduleUrgentVisibleFlush();
      } else {
        scheduleFlush();
      }
    }
  }

  /// Writes at most one frame's worth of pending output, consuming the chunk
  /// that straddles the budget in place so the rest is never copied.
  void _drainChunk({bool adaptBudget = false}) {
    if (_writeInFlight) {
      return;
    }
    final pending = pipeline.pending;
    if (pending.isEmpty) {
      return;
    }
    final chunkBudget = _adaptiveChunkBudget;
    // A quiet/interactive terminal usually has one output segment per
    // flush. Hand its existing String straight to the emulator; only allocate
    // a concatenation buffer when a second segment actually fits the budget.
    var firstPart = '';
    StringBuffer? combined;
    // Preserve the single-segment fast path. Only allocate a run list when
    // the frame crosses a restore/live boundary; never mute genuine live
    // replies by concatenating them with historical bytes.
    var replaying = pending.first.source != _TerminalOutputSource.live;
    List<({String text, bool replaying})>? completedRuns;
    var written = 0;
    var restoreWritten = 0;
    var liveWritten = 0;
    while (pending.isNotEmpty && written < chunkBudget) {
      final segment = pending.first;
      final head = segment.head;
      final available = segment.remaining;
      final remaining = chunkBudget - written;
      final int consumed;
      final String part;
      if (available <= remaining) {
        consumed = available;
        part = segment.remainingText;
      } else {
        // Absolute index, because the budget is measured from the head, not
        // from the start of the chunk.
        final cutoff = _terminalOutputChunkCutoff(
          segment.text,
          head + remaining,
        );
        if (cutoff <= head) {
          break;
        }
        consumed = cutoff - head;
        part = segment.text.substring(head, cutoff);
      }
      final segmentReplaying = segment.source != _TerminalOutputSource.live;
      if (written > 0 && replaying != segmentReplaying) {
        (completedRuns ??= []).add((
          text: combined?.toString() ?? firstPart,
          replaying: replaying,
        ));
        firstPart = part;
        combined = null;
        replaying = segmentReplaying;
      } else if (written == 0) {
        firstPart = part;
      } else {
        (combined ??= StringBuffer(firstPart)).write(part);
      }
      pipeline.consume(segment, consumed);
      written += consumed;
      if (segment.source == _TerminalOutputSource.restore) {
        restoreWritten += consumed;
      } else if (segment.source == _TerminalOutputSource.live) {
        liveWritten += consumed;
      }
    }
    if (written == 0) {
      return;
    }
    if (liveWritten > 0 && _interactiveFlushRequested) {
      _servedInteractiveInputGeneration = _interactiveInputGeneration;
    }
    final shouldAdapt = adaptBudget && written >= chunkBudget - 1;
    final blockingClock = shouldAdapt ? (Stopwatch()..start()) : null;
    final generation = _writeGeneration;
    Future<Duration>? writeFuture;
    void applyRun(String text, bool replaying) {
      if (generation != _writeGeneration || _host.isDisposed) {
        return;
      }
      final previous = writeFuture;
      if (previous == null) {
        writeFuture = _host.writeToTerminal(text, replaying: replaying);
      } else {
        // Asynchronous parsers must finish the previous run before the next
        // one is applied. A replaced snapshot invalidates the whole frame.
        writeFuture = previous.then((elapsed) async {
          if (generation != _writeGeneration || _host.isDisposed) {
            return elapsed;
          }
          return elapsed +
              (await _host.writeToTerminal(text, replaying: replaying) ??
                  Duration.zero);
        });
      }
    }

    if (completedRuns != null) {
      for (final run in completedRuns) {
        applyRun(run.text, run.replaying);
      }
    }
    applyRun(combined?.toString() ?? firstPart, replaying);
    final pendingWrite = writeFuture;
    if (pendingWrite == null) {
      _completeWrite(
        generation: generation,
        written: written,
        restoreWritten: restoreWritten,
        chunkBudget: chunkBudget,
        blockingClock: blockingClock,
      );
      return;
    }

    blockingClock?.stop();
    _writeInFlightGeneration = generation;
    unawaited(
      pendingWrite.then(
        (uiApplyTime) => _completeWrite(
          generation: generation,
          written: written,
          restoreWritten: restoreWritten,
          chunkBudget: chunkBudget,
          blockingClock: blockingClock,
          asyncUiApplyTime: shouldAdapt ? uiApplyTime : null,
        ),
        onError: (Object error, StackTrace stackTrace) {
          if (_writeInFlightGeneration == generation) {
            _writeInFlightGeneration = null;
          }
          if (generation == _writeGeneration) {
            FlutterError.reportError(
              FlutterErrorDetails(
                exception: error,
                stack: stackTrace,
                library: 'terminal runtime',
                context: ErrorDescription('applying terminal output'),
              ),
            );
          }
          _scheduleAfterWrite();
        },
      ),
    );
  }

  void _completeWrite({
    required int generation,
    required int written,
    required int restoreWritten,
    required int chunkBudget,
    required Stopwatch? blockingClock,
    Duration? asyncUiApplyTime,
  }) {
    if (_writeInFlightGeneration == generation) {
      _writeInFlightGeneration = null;
    }
    if (blockingClock != null && blockingClock.isRunning) {
      blockingClock.stop();
    }
    if (generation == _writeGeneration) {
      if (blockingClock != null) {
        final sample = _terminalOutputAdaptiveSample(
          wallTime: blockingClock.elapsed,
          asyncUiApplyTime: asyncUiApplyTime,
        );
        _adaptiveChunkBudget = _terminalOutputNextAdaptiveChunkBudget(
          currentChars: chunkBudget,
          parseTime: sample,
        );
      }
      _host.advanceRestore(restoreWritten);
      _host.advancePointerInputCatchUp(written);
    }
    _scheduleAfterWrite();
  }

  void _scheduleAfterWrite() {
    if (_host.isDisposed || pipeline.pending.isEmpty) {
      return;
    }
    if (_host.isOutputVisible) {
      if (_interactiveFlushRequested) {
        _scheduleUrgentVisibleFlush();
      } else {
        scheduleFlush();
      }
      return;
    }
    if (pipeline.liveLength > _terminalOutputHiddenCatchUpTargetChars) {
      _scheduleHiddenCatchUp();
    }
  }

  void clearPending() {
    _writeGeneration += 1;
    _writeInFlightGeneration = null;
    _hiddenCatchUpScheduled = false;
    pipeline.cancelDeferredFlush();
    pipeline.clear();
  }
}
