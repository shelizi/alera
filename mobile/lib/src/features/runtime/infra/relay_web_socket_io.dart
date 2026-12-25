import 'package:web_socket_channel/io.dart';
import 'package:web_socket_channel/web_socket_channel.dart';

/// Opens a relay socket authorized by a short-lived grant.
WebSocketChannel connectRelayWebSocket(
  Uri url, {
  required String grant,
  required List<String> protocols,
  required Duration connectTimeout,
}) => IOWebSocketChannel.connect(
  url,
  headers: <String, dynamic>{'authorization': 'Bearer $grant'},
  protocols: protocols.isEmpty ? null : protocols,
  connectTimeout: connectTimeout,
);
