import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// Local, opt-in profiling for the actual History/Graph load path.
/// Enable using --dart-define=ALERA_GIT_HISTORY_PERF=true. No repository,
/// connection, ref, commit or user identifiers are emitted.
final mobileGitHistoryPerfProvider = Provider<MobileGitHistoryPerf?>((ref) {
  if (!const bool.fromEnvironment('ALERA_GIT_HISTORY_PERF')) return null;
  final clock = Stopwatch()..start();
  final logger = Logger('MobileGitHistoryPerf');
  return MobileGitHistoryPerf(
    nowUs: () => clock.elapsedMicroseconds,
    emit: (sample) => logger.info(jsonEncode(sample)),
  );
});

class MobileGitHistoryPerf {
  MobileGitHistoryPerf({
    required this.nowUs,
    required this.emit,
  });

  final int Function() nowUs;
  final void Function(Map<String, Object?>) emit;

  MobileGitHistoryTiming begin(String entry) =>
      MobileGitHistoryTiming._(this, entry, nowUs());
}

/// One view-load attempt, optionally shared by the saved-ref resolver and
/// the child History view. "Frame" means a Flutter post-frame callback, NOT
/// GPU raster completion or physical screen presentation. Client calls
/// include response decoding (and internal fallback if any), not pure RTT.
class MobileGitHistoryTiming {
  MobileGitHistoryTiming._(this._perf, this._entry, this._startUs);

  final MobileGitHistoryPerf _perf;
  final String _entry;
  final int _startUs;
  int _clientCalls = 0;
  int _clientWaitUs = 0;
  int _sharedReadWaitUs = 0;
  int? _firstFrameUs;
  bool? _firstFrameCached;
  int? _dataReadyUs;
  int? _freshFrameUs;
  int? _commits;
  int? _refs;
  bool _finished = false;

  int get _elapsed => _perf.nowUs() - _startUs;
  bool get finished => _finished;

  Future<T> clientRead<T>(Future<T> Function() read) async {
    final start = _perf.nowUs();
    _clientCalls++;
    try {
      return await read();
    } finally {
      _clientWaitUs += _perf.nowUs() - start;
    }
  }

  /// Wall time spent awaiting the cache loader, including a shared pending
  /// request when this view did not start its own client call.
  Future<T> sharedRead<T>(Future<T> Function() read) async {
    final start = _perf.nowUs();
    try {
      return await read();
    } finally {
      _sharedReadWaitUs += _perf.nowUs() - start;
    }
  }

  void dataReady({required int commits, required int refs}) {
    if (_finished) return;
    _dataReadyUs ??= _elapsed;
    _commits = commits;
    _refs = refs;
  }

  void frame({required bool fresh}) {
    if (_finished) return;
    // A retired/unverified view cannot be counted as a fresh frame.
    if (fresh && _dataReadyUs == null) return;
    _firstFrameUs ??= _elapsed;
    _firstFrameCached ??= !fresh;
    if (fresh) {
      _freshFrameUs = _elapsed;
      _finish('ok');
    }
  }

  void fail() => _finish('failed');

  void _finish(String outcome) {
    if (_finished) return;
    _finished = true;
    final sample = <String, Object?>{
      'entry': _entry,
      'outcome': outcome,
      'clientCalls': _clientCalls,
      'clientWaitUs': _clientWaitUs,
      'sharedReadWaitUs': _sharedReadWaitUs,
      'firstFrameUs': _firstFrameUs,
      'firstFrameCached': _firstFrameCached,
      'dataReadyUs': _dataReadyUs,
      'freshFrameUs': _freshFrameUs,
      'readyToFrameUs': _freshFrameUs == null || _dataReadyUs == null
          ? null
          : _freshFrameUs! - _dataReadyUs!,
      'commits': _commits,
      'refs': _refs,
    };
    try {
      _perf.emit(sample);
    } on Object {
      // Local diagnostics must not alter the history result or frame.
    }
  }
}

// No Stopwatch, sample allocation or async wrapper when profiling is off.
extension MobileGitHistoryTimingReads on MobileGitHistoryTiming? {
  Future<T> timeClient<T>(Future<T> Function() read) =>
      this == null ? read() : this!.clientRead(read);
  Future<T> timeShared<T>(Future<T> Function() read) =>
      this == null ? read() : this!.sharedRead(read);
}
