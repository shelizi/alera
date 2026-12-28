import 'dart:async';
import 'dart:io';

enum NetworkCondition {
  open,

  /// A lossy path: the connection is accepted and cut before anything returns.
  cutsNewConnections,

  /// A tunnel that is up but carries nothing. No socket reports an error, and
  /// the address of the phone does not change.
  silent,
}

/// Stands between a client and a server on this machine and behaves like the
/// network of a phone.
final class InterruptibleNetwork {
  InterruptibleNetwork._(this._listener, this._target);

  static Future<InterruptibleNetwork> start({required int target}) async {
    final network = InterruptibleNetwork._(
      await ServerSocket.bind(InternetAddress.loopbackIPv4, 0),
      target,
    );
    network._listener.listen(network._accept);
    return network;
  }

  final ServerSocket _listener;
  final int _target;
  final _sockets = <Socket>[];
  NetworkCondition condition = .open;
  int attempts = 0;

  int get port => _listener.port;

  Future<void> _accept(Socket phone) async {
    attempts++;
    _keep(phone);
    if (condition == .cutsNewConnections) {
      phone.listen((_) => phone.destroy(), onError: (Object _) {});
      return;
    }
    // What is lost in a silent tunnel stays lost for this connection.
    var lost = condition == .silent;
    Socket? host;
    final waiting = <List<int>>[];
    phone.listen(
      (data) {
        lost = lost || condition == .silent;
        if (lost) return;
        (host?.add ?? waiting.add)(data);
      },
      onError: (Object _) {},
      onDone: () => host?.destroy(),
    );
    final opened = host = await Socket.connect(
      InternetAddress.loopbackIPv4,
      _target,
    );
    _keep(opened);
    waiting.forEach(opened.add);
    opened.listen(
      (data) {
        lost = lost || condition == .silent;
        if (!lost) phone.add(data);
      },
      onError: (Object _) {},
      onDone: () => lost ? null : phone.destroy(),
    );
  }

  void _keep(Socket socket) {
    _sockets.add(socket);
    unawaited(socket.done.then<void>((_) {}, onError: (Object _) {}));
  }

  Future<void> dispose() async {
    await _listener.close();
    for (final socket in _sockets) {
      socket.destroy();
    }
  }
}
