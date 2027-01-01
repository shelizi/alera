import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/domain/web_host_retry_policy.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const offline = AleraCloudException(
    'The runtime is offline or has not enabled relay access.',
    statusCode: 404,
    code: 'runtime_unavailable',
  );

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
