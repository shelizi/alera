import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';

/// Raised when a desktop driver takes the terminal viewport back.
class const DesktopReclaimedTerminal() implements Exception {
  @override
  String toString() => 'Desktop took back the terminal';
}

/// A live terminal attachment with its replay snapshot and filtered output.
class TerminalTabSession({
  required final String sessionId,
  required List<int> snapshot,
  required final bool running,
  required this.output,
  this.replaySource,
  this.created = false,
  this.snapshotCols,
  final int? snapshotRows,
  final MobileTerminalLineHistory? lineHistory,
  final MobileTerminalPortableHistory? portableHistory,
}) {
  this : _snapshot = _TerminalSnapshotPayload(snapshot);

  final _TerminalSnapshotPayload _snapshot;

  /// Opaque identity of the authenticated connection that supplied this
  /// snapshot. A cache entry cannot be reused on another connection.
  final Object? replaySource;
  final bool created;

  /// The size the snapshot was written at, absent on a host that predates the
  /// field. The emulator replays there before taking the phone's own size.
  final int? snapshotCols;

  /// Carries full events so resync replacement stays ordered with live output.
  final Stream<MobileTerminalOutputEvent> output;

  /// Transfers restore bytes without retaining rendered scrollback twice.
  List<int> takeSnapshot() => _snapshot.take();

  int get retainedSnapshotBytes => _snapshot.retainedBytes;
}

class _TerminalSnapshotPayload(var List<int>? _bytes) {
  int get retainedBytes => _bytes?.length ?? 0;

  List<int> take() {
    final value = _bytes;
    _bytes = null;
    return value ?? const <int>[];
  }
}
