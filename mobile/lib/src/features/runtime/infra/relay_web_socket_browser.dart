import 'package:web_socket_channel/html.dart';
import 'package:web_socket_channel/web_socket_channel.dart';

/// Matches `GRANT_PROTOCOL_PREFIX` in the self-hosted relay.
const String relayGrantProtocolPrefix = 'alera-relay-grant.';

/// Browsers cannot set `Authorization` on a WebSocket, so the grant travels as
/// an extra subprotocol. It stays out of the URL, which proxies and history log.
WebSocketChannel connectRelayWebSocket(
  Uri url, {
  required String grant,
  required List<String> protocols,
  required Duration connectTimeout,
}) => HtmlWebSocketChannel.connect(
  url,
  protocols: <String>[...protocols, '$relayGrantProtocolPrefix$grant'],
);
