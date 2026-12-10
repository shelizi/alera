part of 'mobile_runtime_client.dart';

/// Bridges the time between the wire reply and the eventual UI subscription.
/// The Host orders older terminal frames before its snapshot response, and
/// newer frames after it. Subscribe at that boundary, never to pre-reply data.
class _TerminalAttachmentOutput implements MobileTerminalAttachmentOutput {
  _TerminalAttachmentOutput(
    Stream<MobileTerminalOutputEvent> source, {
    required this.onClaimOrRelease,
  }) {
    _controller = StreamController<MobileTerminalOutputEvent>(
      onListen: _claim,
      onPause: () => _paused = true,
      onResume: () {
        _paused = false;
        _drain();
      },
      onCancel: discard,
    );
    _subscription = source.listen(
      _receive,
      onError: (Object error, StackTrace stackTrace) => fail(error, stackTrace),
      onDone: () => fail(const RuntimeConnectionLost()),
    );
    _expiry = Timer(const Duration(seconds: 10), () {
      fail(StateError('Terminal output handoff expired. Reconnect the tab.'));
    });
  }

  static const _maxBufferedBytes = 4 * 1024 * 1024;
  static const _maxBufferedEvents = 512;

  final void Function() onClaimOrRelease;
  final _buffer = <MobileTerminalOutputEvent>[];
  late final StreamController<MobileTerminalOutputEvent> _controller;
  late final StreamSubscription<MobileTerminalOutputEvent> _subscription;
  late final Timer _expiry;
  int _bytes = 0;
  bool _claimed = false;
  bool _paused = false;
  bool _closed = false;

  @override
  Stream<MobileTerminalOutputEvent> get stream => _controller.stream;

  void _claim() {
    _claimed = true;
    _expiry.cancel();
    onClaimOrRelease();
    _drain();
  }

  void _receive(MobileTerminalOutputEvent event) {
    if (_closed) return;
    if (_claimed && !_paused && _buffer.isEmpty) {
      _controller.add(event);
      return;
    }
    // Replacing snapshots supersede everything buffered before them.
    if (event.replacesScrollback) {
      _buffer.clear();
      _bytes = 0;
    }
    if (_buffer.length >= _maxBufferedEvents ||
        event.data.length > _maxBufferedBytes - _bytes) {
      fail(StateError('Terminal output handoff overflow. Reconnect the tab.'));
      return;
    }
    _buffer.add(event);
    _bytes += event.data.length;
  }

  void _drain() {
    if (_closed || !_claimed || _paused) return;
    for (final event in _buffer) {
      _controller.add(event);
    }
    _buffer.clear();
    _bytes = 0;
  }

  void fail(Object error, [StackTrace? stackTrace]) {
    if (_closed) return;
    _controller.addError(error, stackTrace);
    discard();
  }

  @override
  void discard() {
    if (_closed) return;
    _closed = true;
    _expiry.cancel();
    onClaimOrRelease();
    _buffer.clear();
    _bytes = 0;
    unawaited(_subscription.cancel());
    unawaited(_controller.close());
  }
}
