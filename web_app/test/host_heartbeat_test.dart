import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_heartbeat.dart';
import 'package:flutter_test/flutter_test.dart';

class _Client extends Fake implements MobileRuntimeClient {
  /// The replies still to be lost.
  int unanswered = 0;
  int probes = 0;

  /// Whether other frames arrive while a reply is missing.
  bool receiving = false;

  @override
  DateTime? lastActivityAt;

  @override
  bool get isConnectionUsable => true;

  @override
  Future<void> probeConnection([
    Duration timeout = const Duration(seconds: 4),
  ]) async {
    probes++;
    if (unanswered == 0) return;
    unanswered--;
    if (receiving) lastActivityAt = DateTime.utc(2027, 1, 1, 0, 0, probes);
    throw TimeoutException('no reply', timeout);
  }
}

void main() {
  late _Client client;
  late int silent;
  late HostHeartbeat heartbeat;

  void open() {
    client = _Client();
    silent = 0;
    heartbeat = HostHeartbeat(client: client, onSilent: () => silent++)
      ..start();
    addTearDown(heartbeat.stop);
  }

  testWidgets('a connection that stops answering is given up once', (
    tester,
  ) async {
    open();
    client.unanswered = 99;
    await tester.pump(HostHeartbeat.interval);
    await tester.pump(HostHeartbeat.interval);
    expect(silent, 1);
    expect(client.probes, 2);
  });

  testWidgets('one lost reply keeps the connection', (tester) async {
    open();
    client.unanswered = 1;
    await tester.pump(HostHeartbeat.interval);
    expect(silent, 0);
    expect(client.probes, 2);
    heartbeat.stop();
  });

  testWidgets('a slow path that still delivers is kept', (tester) async {
    open();
    client
      ..unanswered = 2
      ..receiving = true;
    await tester.pump(HostHeartbeat.interval);
    expect(silent, 0);
    heartbeat.stop();
  });

  testWidgets('the network coming back is checked at once, unless hidden', (
    tester,
  ) async {
    open();
    heartbeat.networkRestored();
    await tester.pump();
    expect(client.probes, 1);
    heartbeat
      ..pause()
      ..networkRestored();
    await tester.pump(HostHeartbeat.interval * 2);
    expect(client.probes, 1);
    heartbeat.stop();
  });

  testWidgets('a hidden page asks nothing and checks when seen again', (
    tester,
  ) async {
    open();
    heartbeat.pause();
    await tester.pump(HostHeartbeat.interval * 3);
    expect(client.probes, 0);
    heartbeat.wake();
    await tester.pump();
    expect(client.probes, 1);
    heartbeat.stop();
  });
}
