import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/domain/web_host_retry_policy.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;

void main() {
  const offline = AleraCloudException(
    'The runtime is offline or has not enabled relay access.',
    statusCode: 404,
    code: 'runtime_unavailable',
  );

  test('an open chat stays while the network or the relay is gone', () {
    for (final error in [
      offline,
      const AleraCloudException('Cloud request failed', statusCode: 502),
      http.ClientException('Failed to fetch'),
      const RuntimeConnectionLost(),
      const HostUnreachableException(),
    ]) {
      expect(keepsOpenChat(error), isTrue, reason: '$error');
    }
    for (final error in [
      const AleraCloudException('Not approved.', statusCode: 403),
      const AleraCloudException('Signed out.', statusCode: 401),
      const RuntimeConnectionReplaced(),
      const RelayPeerRefused(),
      StateError('Pair this Host again.'),
    ]) {
      expect(keepsOpenChat(error), isFalse, reason: '$error');
    }
  });

  test('an initially offline Host waits for the user to retry', () {
    expect(WebHostRetryPolicy().shouldRetry(offline), isFalse);
  });

  test('ordinary temporary cloud failures still retry', () {
    expect(
      WebHostRetryPolicy().shouldRetry(
        const AleraCloudException('Cloud is unavailable.', statusCode: 503),
      ),
      isTrue,
    );
  });

  test('a dropped Host link keeps retrying while the relay is offline', () {
    final policy = WebHostRetryPolicy()
      ..connected()
      ..connectionLost(const RuntimeConnectionLost());

    expect(policy.shouldRetry(offline), isTrue);

    policy.connected();
    expect(policy.shouldRetry(offline), isFalse);
  });

  test('a replaced browser connection does not start a retry fight', () {
    final policy = WebHostRetryPolicy()
      ..connected()
      ..connectionLost(const RuntimeConnectionReplaced());

    expect(policy.shouldRetry(offline), isFalse);
  });

  test('a working Host link that ends in a protocol error is opened again', () {
    const rejected = RelayCryptoException('Relay authorization was rejected.');
    final policy = WebHostRetryPolicy()
      ..connected()
      ..connectionLost(rejected);

    expect(policy.shouldRetry(rejected), isTrue);
    expect(policy.shouldRetry(StateError('The Host is starting.')), isTrue);
  });

  test('a first connection refused for its protocol waits for the user', () {
    expect(
      WebHostRetryPolicy().shouldRetry(
        const RelayCryptoException('Relay authorization was rejected.'),
      ),
      isFalse,
    );
  });

  WebHostRetryPolicy lost() => WebHostRetryPolicy()
    ..connected()
    ..connectionLost(const RuntimeConnectionLost());

  test('a Host that closes the attempt as refused is not asked again', () {
    expect(lost().shouldRetry(const RelayPeerRefused()), isFalse);
  });

  test(
    'a link closed as refused is tried once, which the Host then answers',
    () {
      final policy = WebHostRetryPolicy()..connected();

      expect(policy.connectionLost(const RelayPeerRefused()), isTrue);
      expect(policy.shouldRetry(const RelayPeerRefused()), isFalse);
    },
  );

  test('a refused greeting stops, a busy Host is asked again', () {
    Object greeting(String message, {bool connected = true}) =>
        hostGreetingFailure(StateError(message), connected: connected);
    const refused = 'The relay mobile identity is invalid.';
    const busy = 'The runtime host is busy. Retry the request.';

    expect(lost().shouldRetry(greeting(refused)), isFalse);
    expect(lost().shouldRetry(greeting(busy)), isTrue);
    expect(lost().shouldRetry(greeting(refused, connected: false)), isTrue);
  });

  test('a revoked browser is not asked again', () {
    expect(
      lost().shouldRetry(
        const AleraCloudException(
          'The account session is invalid or revoked.',
          statusCode: 401,
          code: 'invalid_session',
        ),
      ),
      isFalse,
    );
  });

  test('a relay refusal is not treated as a temporary offline Host', () {
    final policy = WebHostRetryPolicy()
      ..connected()
      ..connectionLost(const RuntimeConnectionLost());

    expect(
      policy.shouldRetry(
        const AleraCloudException(
          'Relay access was revoked.',
          statusCode: 403,
          code: 'relay_disabled',
        ),
      ),
      isFalse,
    );
  });
}
