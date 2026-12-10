import 'dart:async';
import 'dart:convert';
import 'dart:developer' as developer;

import 'package:logging/logging.dart';

/// Complement the view-load metrics with actual, accepted History RPCs.
/// Client APIs may perform fallback reads; a shared-cache waiter may send
/// none. This measures each request independently at the transport boundary.
const _enabled = bool.fromEnvironment('ALERA_GIT_HISTORY_PERF');

enum MobileGitHistoryWireMode {
  firstPage,
  nextPage,
  conditional,
  savedBranch,
  savedBranchConditional,
  tag,
  legacy,
}

enum MobileGitHistoryWireOutcome { ok, timeout, error }

typedef MobileGitHistoryWireSample = ({
  int sequence,
  MobileGitHistoryWireMode mode,
  int elapsedUs,
  MobileGitHistoryWireOutcome outcome,
});

typedef MobileGitHistoryWireSink = void Function(MobileGitHistoryWireSample);

abstract final class MobileGitHistoryWirePerf {
  static final Object _sinkKey = Object();
  static int _sequence = 0;
  static final Logger _logger = Logger('MobileGitHistoryWirePerf');

  /// Scoped injection for local tests, without changing the build flag or
  /// attaching a process-wide listener. Concurrent captures stay isolated.
  static T capture<T>(MobileGitHistoryWireSink sink, T Function() action) =>
      runZoned(action, zoneValues: {_sinkKey: sink});

  static MobileGitHistoryWireTiming? begin(
    String type,
    Map<String, Object?> payload,
  ) {
    if (type != 'mobile.workspaceGit.history') return null;
    final sink = Zone.current[_sinkKey] as MobileGitHistoryWireSink?;
    if (!_enabled && sink == null) return null;
    final mode = payload['savedBranchRef'] != null
        ? (payload['knownSnapshot'] != null
            ? MobileGitHistoryWireMode.savedBranchConditional
            : MobileGitHistoryWireMode.savedBranch)
        : payload['cursor'] != null
        ? MobileGitHistoryWireMode.nextPage
        : payload['knownSnapshot'] != null
        ? MobileGitHistoryWireMode.conditional
        : payload['selectedTag'] != null
        ? MobileGitHistoryWireMode.tag
        : payload['paged'] == true
        ? MobileGitHistoryWireMode.firstPage
        : MobileGitHistoryWireMode.legacy;
    return MobileGitHistoryWireTiming._(++_sequence, mode, sink ?? _emit);
  }

  static void _emit(MobileGitHistoryWireSample sample) {
    // Deliberately omit IDs from the wire protocol, branch names, paths,
    // commit data, credentials, payloads and exception text.
    final fields = <String, Object>{
      'sequence': sample.sequence,
      'mode': sample.mode.name,
      'elapsedUs': sample.elapsedUs,
      'outcome': sample.outcome.name,
    };
    developer.Timeline.instantSync('Alera.GitHistory.wireRpc', arguments: fields);
    _logger.info(jsonEncode(fields));
  }
}

class MobileGitHistoryWireTiming {
  MobileGitHistoryWireTiming._(this._sequence, this._mode, this._sink);
  final int _sequence;
  final MobileGitHistoryWireMode _mode;
  final MobileGitHistoryWireSink _sink;
  final Stopwatch _clock = Stopwatch()..start();

  /// From encoded request admission through transport/Host/response decode.
  /// Does not measure pure network RTT, model parsing or physical display.
  Future<T> observe<T>(Future<T> reply) async {
    var outcome = MobileGitHistoryWireOutcome.ok;
    try {
      return await reply;
    } on TimeoutException {
      outcome = MobileGitHistoryWireOutcome.timeout;
      rethrow;
    } on Object {
      outcome = MobileGitHistoryWireOutcome.error;
      rethrow;
    } finally {
      _clock.stop();
      try {
        _sink((
          sequence: _sequence,
          mode: _mode,
          elapsedUs: _clock.elapsedMicroseconds,
          outcome: outcome,
        ));
      } on Object {
        // Diagnostics failures must not change any request result.
      }
    }
  }
}
