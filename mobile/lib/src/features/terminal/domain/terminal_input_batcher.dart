import 'dart:async';
import 'dart:typed_data';

/// Batches raw keystrokes in a microtask without waiting for network ACKs.
/// Each pending batch has a shared completion and a bounded byte buffer.
class TerminalInputBatcher {
  TerminalInputBatcher(this._send, {this.maxBatchBytes = 64 * 1024});

  final Future<void> Function(List<int>) _send;
  final int maxBatchBytes;
  _PendingInput? _pending;
  bool _disposed = false;

  Future<void> write(List<int> bytes) {
    if (_disposed || bytes.isEmpty) return Future<void>.value();
    if ((_pending?.bytes.length ?? 0) + bytes.length > maxBatchBytes) {
      flush();
    }
    // Preserve the pre-existing behavior of unusually large individual writes.
    if (bytes.length > maxBatchBytes) {
      return Future<void>.sync(() => _send(bytes));
    }
    final pending = _pending;
    if (pending != null) {
      pending.bytes.add(bytes);
      return pending.sent.future;
    }
    final next = _PendingInput()..bytes.add(bytes);
    _pending = next;
    scheduleMicrotask(() {
      if (identical(_pending, next)) flush();
    });
    return next.sent.future;
  }

  /// Start sending pending keys before a paste or composed command.
  /// Do not await the ACK: subsequent requests retain transport pipelining.
  void flush() {
    final pending = _pending;
    if (pending == null) return;
    _pending = null;
    final bytes = pending.bytes.takeBytes();
    pending.sent.complete(Future<void>.sync(() => _send(bytes)));
  }

  /// A closing tab cannot dispatch queued keys to a later attachment.
  void dispose() {
    _disposed = true;
    final pending = _pending;
    _pending = null;
    pending?.sent.complete();
  }
}

class _PendingInput {
  final BytesBuilder bytes = BytesBuilder(copy: true);
  final Completer<void> sent = Completer<void>();
}
