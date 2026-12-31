import 'dart:async';
import 'dart:io';

import 'package:alera_mobile/src/app/localization/mobile_strings.dart';
import 'package:alera_mobile/src/features/runtime/application/remote_runtime_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_reachability.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:web_socket_channel/web_socket_channel.dart';

void main() {
  test('what a screen shows about a lost connection is translated', () {
    for (final problem in <Exception>[
      const HostUnreachableException(),
      const RuntimeConnectionLost(),
      const RuntimeConnectionReplaced(),
    ]) {
      expect(mobileStrings['$problem'], hasLength(3), reason: '$problem');
    }
  });

  group('normalizeHostConnectionError', () {
    test('classifies Android no-route failures as host unreachable', () {
      final socketError = SocketException(
        'No route to host',
        osError: const OSError('No route to host', 113),
        address: InternetAddress('100.110.226.69'),
        port: 42530,
      );
      final channelError = WebSocketChannelException.from(socketError);

      final normalized = normalizeHostConnectionError(channelError);

      expect(normalized, isA<HostUnreachableException>());
      expect(
        (normalized as HostUnreachableException).cause,
        same(channelError),
      );
      expect(isHostReachabilityFailure(normalized), isTrue);
    });

    test('classifies connection timeouts as host unreachable', () {
      final timeout = TimeoutException('Connection timed out.');

      final normalized = normalizeHostConnectionError(timeout);

      expect(normalized, isA<HostUnreachableException>());
    });

    test('classifies message-only transport failures', () {
      final channelError = WebSocketChannelException(
        'SocketException: No route to host (OS Error: No route to host, errno = 113)',
      );

      final normalized = normalizeHostConnectionError(channelError);

      expect(normalized, isA<HostUnreachableException>());
    });

    test('classifies a socket closed before websocket headers', () {
      final channelError = WebSocketChannelException.from(
        const HttpException(
          'Connection closed before full header was received',
        ),
      );

      final normalized = normalizeHostConnectionError(channelError);

      expect(normalized, isA<HostUnreachableException>());
      expect(isRelayFallbackTransportFailure(channelError), isTrue);
    });

    test('classifies a connection cut during the TLS handshake', () {
      for (final error in const [
        HandshakeException('Connection terminated during handshake'),
        HandshakeException(
          'Handshake error in client',
          OSError('Connection reset by peer', 104),
        ),
      ]) {
        final channelError = WebSocketChannelException.from(error);
        expect(
          normalizeHostConnectionError(channelError),
          isA<HostUnreachableException>(),
        );
        expect(isRelayFallbackTransportFailure(channelError), isTrue);
      }
      const refused = HandshakeException(
        'Handshake error in client',
        OSError('CERTIFICATE_VERIFY_FAILED: self signed certificate', 0),
      );
      expect(normalizeHostConnectionError(refused), same(refused));
      expect(isHostCertificateFailure(refused), isTrue);
    });

    test('classifies a proxy whose Host is away', () {
      Object answer(int status) => normalizeHostConnectionError(
        WebSocketChannelException.from(
          WebSocketException(
            "Connection to 'wss://host' was not upgraded to websocket, "
            'HTTP status code: $status',
          ),
        ),
      );
      expect(answer(502), isA<HostUnreachableException>());
      expect(answer(401), isNot(isA<HostUnreachableException>()));
    });

    test('preserves TLS, protocol, and programming failures', () {
      final tlsError = WebSocketChannelException.from(
        const HandshakeException('Certificate verification failed.'),
      );
      final protocolError = WebSocketChannelException(
        'The server returned HTTP status 401.',
      );
      final stateError = StateError('Device token is invalid.');
      final formatError = const FormatException('Malformed host response.');

      expect(normalizeHostConnectionError(tlsError), same(tlsError));
      expect(normalizeHostConnectionError(protocolError), same(protocolError));
      expect(normalizeHostConnectionError(stateError), same(stateError));
      expect(normalizeHostConnectionError(formatError), same(formatError));
      expect(isHostReachabilityFailure(tlsError), isFalse);
    });
  });

  group('isRelayFallbackTransportFailure', () {
    test('accepts only normalized reachability failures', () {
      final socketError = const SocketException('Connection refused');

      expect(isRelayFallbackTransportFailure(socketError), isTrue);
      expect(
        isRelayFallbackTransportFailure(HostUnreachableException(socketError)),
        isTrue,
      );
      expect(
        isRelayFallbackTransportFailure(const RuntimeConnectionLost()),
        isTrue,
      );
    });

    test('does not hide TLS or protocol failures behind relay fallback', () {
      final tlsError = WebSocketChannelException.from(
        const HandshakeException('Certificate verification failed.'),
      );
      final protocolError = WebSocketChannelException(
        'The server returned HTTP status 401.',
      );

      expect(isRelayFallbackTransportFailure(tlsError), isFalse);
      expect(isRelayFallbackTransportFailure(protocolError), isFalse);
      expect(
        isRelayFallbackTransportFailure(HostUnreachableException(tlsError)),
        isFalse,
      );
    });
  });
}
