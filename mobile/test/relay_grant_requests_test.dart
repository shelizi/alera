import 'dart:async';

import 'package:alera_mobile/src/features/accounts/domain/cloud_account_session.dart';
import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:alera_mobile/src/features/runtime/domain/connection_attempt.dart';
import 'package:alera_mobile/src/features/runtime/domain/relay_grant_requests.dart';
import 'package:flutter_test/flutter_test.dart';

const _host = (accountId: 'account', runtimeId: 'host');
const _other = (accountId: 'account', runtimeId: 'other');
const _otherAccount = (accountId: 'different', runtimeId: 'host');

void main() {
  test('Server cooldown survives cancelled callers and does not block other hosts or accounts', () async {
    var now = Duration.zero;
    final requests = RelayGrantRequests(elapsed: () => now);
    final previous = ConnectionAttempt();
    final reply = Completer<CloudRelayGrant>();
    final firstStarted = Completer<void>();
    var requestsSent = 0;
    final retired = previous.run(
      () => requests.request(_host, () {
        requestsSent++;
        firstStarted.complete();
        return reply.future;
      }),
    );
    final cancelled = expectLater(retired, throwsA(isA<TimeoutException>()));
    await firstStarted.future;
    previous.cancel();
    await cancelled;
    final next = ConnectionAttempt();
    addTearDown(next.cancel);
    final replacement = next.run(
      () => requests.request(_host, () async {
        requestsSent++;
        return _grant('replacement');
      }),
    );
    final blocked = expectLater(
      replacement,
      throwsA(
        isA<AleraCloudException>().having(
          (error) => error.retryAfter,
          'retryAfter',
          const Duration(seconds: 9),
        ),
      ),
    );
    expect(
      (await requests.request(_other, () async => _grant('other'))).grant,
      'other',
    );
    expect(
      (await requests.request(
        _otherAccount,
        () async => _grant('account'),
      )).grant,
      'account',
    );
    expect(requestsSent, 1);
    reply.completeError(
      const AleraCloudException(
        'busy',
        statusCode: 429,
        retryAfter: Duration(seconds: 9),
      ),
    );
    await blocked;
    now += const Duration(seconds: 3);
    await expectLater(
      requests.request(_host, () async {
        requestsSent++;
        return _grant('early');
      }),
      throwsA(
        isA<AleraCloudException>().having(
          (error) => error.retryAfter,
          'remaining',
          const Duration(seconds: 6),
        ),
      ),
    );
    expect(requestsSent, 1);
    now += const Duration(seconds: 6);
    expect(
      (await requests.request(_host, () async {
        requestsSent++;
        return _grant('new');
      })).grant,
      'new',
    );
    expect(requestsSent, 2);
  });

  test(
    'Concurrent callers serialize requests without reusing grants',
    () async {
      final requests = RelayGrantRequests();
      final first = Completer<CloudRelayGrant>();
      final pending = requests.request(_host, () => first.future);
      var started = false;
      final replacement = requests.request(_host, () async {
        started = true;
        return _grant('second');
      });
      await Future<void>.delayed(Duration.zero);
      expect(started, isFalse);
      first.complete(_grant('first'));
      expect((await pending).grant, 'first');
      expect((await replacement).grant, 'second');
      expect(started, isTrue);
    },
  );

  test('An expired waiter cannot issue a delayed request', () async {
    final requests = RelayGrantRequests();
    final first = Completer<CloudRelayGrant>();
    final pending = requests.request(_host, () => first.future);
    final attempt = ConnectionAttempt();
    var sent = false;
    final waiting = attempt.run(
      () => requests.request(_host, () async {
        sent = true;
        return _grant('cancelled');
      }),
    );
    final cancelled = expectLater(waiting, throwsA(isA<TimeoutException>()));
    attempt.cancel();
    await cancelled;
    first.complete(_grant('first'));
    await pending;
    await Future<void>.delayed(Duration.zero);
    expect(sent, isFalse);
    expect(
      (await requests.request(_host, () async => _grant('fresh'))).grant,
      'fresh',
    );
  });

  test('429 without Retry-After has a minimum local cooldown', () async {
    var now = Duration.zero;
    final requests = RelayGrantRequests(elapsed: () => now);
    await expectLater(
      requests.request(_host, () async {
        throw const AleraCloudException('busy', statusCode: 429);
      }),
      throwsA(isA<AleraCloudException>()),
    );
    now += const Duration(seconds: 1);
    await expectLater(
      requests.request(_host, () async => _grant('early')),
      throwsA(
        isA<AleraCloudException>().having(
          (e) => e.retryAfter,
          'delay',
          const Duration(seconds: 1),
        ),
      ),
    );
    now += const Duration(seconds: 1);
    expect(
      (await requests.request(_host, () async => _grant('ok'))).grant,
      'ok',
    );
  });
}

CloudRelayGrant _grant(String token) => CloudRelayGrant(
  grant: token,
  relayUrl: Uri.parse('ws://127.0.0.1:9000'),
  expiresIn: 120,
  accountId: _host.accountId,
  runtimeId: _host.runtimeId,
  clientId: 'device',
  clientKind: 'mobile',
  clientKeyVersion: 1,
  clientPublicKey: 'public',
  runtimePublicKey: 'runtime',
);
