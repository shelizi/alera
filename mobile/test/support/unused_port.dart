import 'dart:io';
import 'dart:math';

/// A local port on which nothing listens, for a Host that comes back later.
///
/// Test files run at the same time. A port the system chose may be given to
/// another one as soon as it is released, so this stays below the range from
/// which Linux, macOS and Windows choose.
Future<int> unusedLoopbackPort() async {
  final random = Random();
  for (var attempt = 0; attempt < 50; attempt++) {
    final port = 20000 + random.nextInt(12000);
    try {
      final server = await ServerSocket.bind(
        InternetAddress.loopbackIPv4,
        port,
      );
      await server.close();
      return port;
    } on SocketException {
      // Something else uses it.
    }
  }
  throw StateError('No unused local port was found.');
}
