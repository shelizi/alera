import 'dart:async';
import 'dart:io';

/// Opt-in startup diagnostics, independent of Flutter channels and AppLogger.
/// The watchdog reports slow operations without cancelling initialization or
/// starting another copy of an engine or database connection.
final class StartupTrace {
  StartupTrace({
    required void Function(String)? write,
    Duration slowAfter = const Duration(seconds: 15),
  }) : _write = write,
       _slowAfter = slowAfter;

  static final instance = StartupTrace(write: _localWriter());

  final void Function(String)? _write;
  final Duration _slowAfter;
  final Stopwatch _elapsed = Stopwatch()..start();

  static void Function(String)? _localWriter() {
    if (Platform.environment['ALERA_STARTUP_TRACE'] != '1') return null;
    try {
      final file = File(
        '${Directory.systemTemp.path}${Platform.pathSeparator}'
        'alera-startup-$pid-dart.log',
      );
      return (line) {
        file.writeAsStringSync('$line\n', mode: FileMode.append, flush: true);
      };
    } catch (_) {
      return null;
    }
  }

  void mark(String stage) {
    try {
      _write?.call('${_elapsed.elapsedMilliseconds} $stage');
    } catch (_) {
      // A diagnostic write failure must never prevent app startup.
    }
  }

  Future<T> measure<T>(String stage, Future<T> Function() action) async {
    if (_write == null) return action();
    mark('$stage.begin');
    final watchdog = Timer(_slowAfter, () => mark('$stage.pending'));
    try {
      final result = await action();
      mark('$stage.ok');
      return result;
    } catch (error) {
      mark('$stage.error.${error.runtimeType}');
      rethrow;
    } finally {
      watchdog.cancel();
    }
  }
}
