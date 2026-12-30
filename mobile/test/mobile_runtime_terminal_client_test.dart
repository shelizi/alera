import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/terminal_snapshot_bytes.dart';

import 'dart:io';

import 'package:crypto/crypto.dart';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/core.dart';

import 'support/portable_terminal_checkpoint_fixture.dart';

/// A loopback gateway that records every request and answers each one with a
/// payload chosen by [reply].
class _FakeGateway._(
  final HttpServer _server,
  final List<Map<String, Object?>> requests,
) {
  static Future<_FakeGateway> start({
    required Map<String, Object?> Function(Map<String, Object?> request) reply,
    List<Map<String, Object?>> Function(Map<String, Object?> request)?
    beforeReply,
    List<Map<String, Object?>> Function(Map<String, Object?> request)?
    afterReply,
  }) async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final requests = <Map<String, Object?>>[];
    final gateway = _FakeGateway._(server, requests);
    gateway._subscription = server.listen((request) async {
      final socket = await WebSocketTransformer.upgrade(request);
      gateway._sockets.add(socket);
      if (!gateway._firstConnection.isCompleted) {
        gateway._firstConnection.complete();
      }
      socket.listen((raw) {
        if (gateway._closing || socket.readyState != WebSocket.open) return;
        final message = jsonDecode(raw as String) as Map<String, Object?>;
        requests.add(message);
        for (final event in beforeReply?.call(message) ?? const []) {
          socket.add(jsonEncode(event));
        }
        socket.add(
          jsonEncode(<String, Object?>{
            'id': message['id'],
            'ok': true,
            'payload': reply(message),
          }),
        );
        for (final event in afterReply?.call(message) ?? const []) {
          socket.add(jsonEncode(event));
        }
      });
    });
    return gateway;
  }

  bool _closing = false;
  final Completer<void> _firstConnection = Completer<void>();

  Future<void> get whenConnected =>
      _firstConnection.future.timeout(const Duration(seconds: 5));

  final List<WebSocket> _sockets = <WebSocket>[];
  StreamSubscription<HttpRequest>? _subscription;

  String get endpoint => 'ws://${_server.address.address}:${_server.port}';

  void emit(String event, Map<String, Object?> payload) {
    // WebSocketChannel.ready on the phone can complete just before the
    // server's awaited upgrade adds the socket. Do not silently drop a test
    // event sent at that boundary.
    unawaited(
      whenConnected.then((_) {
        if (_closing) return;
        final encoded = jsonEncode(<String, Object?>{
          'event': event,
          'payload': payload,
        });
        for (final socket in _sockets) {
          if (socket.readyState == WebSocket.open) socket.add(encoded);
        }
      }),
    );
  }

  Future<void> closeSockets() async {
    if (!_closing) await whenConnected;
    for (final socket in _sockets) {
      await socket.close();
    }
    _sockets.clear();
  }

  Future<void> dispose() async {
    _closing = true;
    await closeSockets();
    await _subscription?.cancel();
    await _server.close(force: true);
  }

  List<Map<String, Object?>> requestsOfType(String type) {
    return requests.where((request) => request['type'] == type).toList();
  }

  Map<String, Object?> payloadOf(Map<String, Object?> request) {
    return (request['payload'] as Map<String, Object?>?) ??
        const <String, Object?>{};
  }
}

/// Polls [condition] until it holds. The gateway answers over a real loopback
/// socket, so a fixed number of event-queue drains is a race.
Future<void> _waitUntil(
  bool Function() condition, {
  Duration timeout = const Duration(seconds: 5),
}) async {
  final deadline = DateTime.now().add(timeout);
  while (!condition()) {
    if (DateTime.now().isAfter(deadline)) {
      fail('Condition was not met within $timeout.');
    }
    await Future.pause(const Duration(milliseconds: 5));
  }
}

void main() {
  Map<String, Object?> output(String text, {String session = 'session-1'}) => {
    'event': 'output',
    'payload': {
      'sessionId': session,
      'dataBase64': base64Encode(utf8.encode(text)),
    },
  };

  Map<String, Object?> attachment(
    String tabId, {
    String snapshot = 'history',
  }) => {
    'tab': {
      'id': tabId,
      'workspaceId': 'workspace',
      'kind': 'terminal',
      'title': tabId,
      'payload': {'terminalSessionId': 'session-1'},
    },
    'attachment': {
      'sessionId': 'session-1',
      'running': true,
      'created': false,
      'delta': false,
      'snapshotCols': 80,
      'snapshotRows': 24,
      'snapshotBase64': base64Encode(utf8.encode(snapshot)),
    },
  };

  test('portable attach restores modes, fetches older rows on demand, and retries invalid state', () async {
    final fixture = PortableCheckpointFixture();
    addTearDown(fixture.dispose);
    var corrupt = false;
    final gateway = await _FakeGateway.start(
      reply: (request) {
        final fields = request['payload'] as Map<String, Object?>? ?? {};
        switch (request['type']) {
          case 'mobile.hello':
            return {
              'runtimeCapabilities': [
                mobileTerminalPortableCheckpointCapability,
                mobileTerminalOrderedAttachCapability,
              ],
            };
          case 'terminal.attach':
            final portable = fields['snapshotMode'] == 'portablePagedV1';
            final result = attachment(
              'tab-1',
              snapshot: portable ? 'new' : fixture.recording,
            );
            if (portable) {
              (result['attachment'] as Map<String, Object>).addAll({
                'snapshotMode': 'portablePagedV1',
                'outputCursor': fixture.outputCursor + 3,
                'portableCheckpoint': {
                  ...fixture.envelope,
                  if (corrupt) 'frame': '!',
                },
              });
            }
            return result;
          case 'terminal.historyPage':
            return {
              'sessionId': 'session-1',
              'workspaceId': 'workspace',
              'tabId': 'tab-1',
              ...fixture.page(fields['beforeRow'] as int),
            };
        }
        return {};
      },
    );
    addTearDown(gateway.dispose);
    final client = await MobileRuntimeClient.connect(gateway.endpoint);
    addTearDown(client.dispose);
    await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
    final first = await client.attachTerminal('tab-1');
    final history = first.attachment.portableHistory!;
    expect(utf8.decode(first.attachment.snapshot), 'new');
    expect(gateway.requestsOfType('terminal.historyPage'), isEmpty);
    final terminal = checkpointTerminal();
    addTearDown(terminal.dispose);
    terminal.restorePortableCheckpoint(history.takeInitialState());
    expect(terminal.isUsingAltBuffer, isTrue);
    final page = await history.previous(history.beforeCursor);
    expect(page.endCursor, fixture.before);
    expect(page.lines, isNotEmpty);
    first.outputHandoff?.discard();
    corrupt = true;
    final recovered = await client.attachTerminal('tab-1');
    expect(recovered.attachment.portableHistory, isNull);
    expect(utf8.decode(recovered.attachment.snapshot), fixture.recording);
    final attempts = gateway.requestsOfType('terminal.attach');
    expect(attempts, hasLength(3));
    expect(gateway.payloadOf(attempts.last)['snapshotMode'], isNull);
    recovered.outputHandoff?.discard();
  });

  test(
    'line checkpoint is negotiated and older bytes are fetched only on demand',
    () async {
      final old = 'older\r\n' * 500;
      final latest = 'latest\r\n' * 300;
      final window = <String, Object?>{
        'instanceId': 3,
        'startCursor': 0,
        'beforeCursor': old.length,
        'endCursor': old.length + latest.length,
        'cols': 80,
        'rows': 24,
      };
      var fallback = false;
      final gateway = await _FakeGateway.start(
        reply: (request) {
          if (request['type'] == 'mobile.hello') {
            return {
              'runtimeCapabilities': [
                mobileTerminalLineCheckpointCapability,
                mobileTerminalOrderedAttachCapability,
                mobileTerminalSnapshotPrefixCapability,
              ],
            };
          }
          if (request['type'] == 'terminal.attach') {
            final response = attachment(
              'tab-1',
              snapshot: fallback ? old + latest : latest,
            );
            if (!fallback) {
              (response['attachment'] as Map<String, Object>).addAll(
                <String, Object>{
                  'snapshotMode': 'linePagedV1',
                  'lineHistory': window,
                },
              );
            }
            return response;
          }
          if (request['type'] == 'terminal.historyPage') {
            return {
              'sessionId': 'session-1',
              'workspaceId': 'workspace',
              'tabId': 'tab-1',
              'encoding': 'isolatedLinesV1',
              'window': window,
              'startCursor': 0,
              'endCursor': old.length,
              'rowCount': 500,
              'hasEarlier': false,
              'dataBase64': base64.encode(ascii.encode(old)),
            };
          }
          return {};
        },
      );
      addTearDown(gateway.dispose);
      final client = await MobileRuntimeClient.connect(gateway.endpoint);
      addTearDown(client.dispose);
      await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
      final first = await client.attachTerminal('tab-1');
      expect(ascii.decode(first.attachment.snapshot), latest);
      expect(gateway.requestsOfType('terminal.historyPage'), isEmpty);
      final history = first.attachment.lineHistory!;
      final page = await history.previous(history.beforeCursor);
      expect(ascii.decode(page.bytes), old);
      final request = gateway.payloadOf(
        gateway.requestsOfType('terminal.historyPage').single,
      );
      expect(request['beforeCursor'], old.length);
      expect(request['window'], window);
      first.outputHandoff?.discard();
      fallback = true;
      final second = await client.attachTerminal('tab-1');
      expect(second.attachment.lineHistory, isNull);
      expect(ascii.decode(second.attachment.snapshot), old + latest);
      final attach = gateway.payloadOf(
        gateway.requestsOfType('terminal.attach').last,
      );
      expect(attach['snapshotPrefix'], isNull);
      expect(attach['snapshotMode'], 'linePagedV1');
      second.outputHandoff?.discard();
    },
  );

  test(
    'history pages send exact cursor and reject cross-connection pages',
    () async {
      final gateway = await _FakeGateway.start(
        reply: (request) {
          if (request['type'] == 'mobile.hello') {
            return {
              'runtimeCapabilities': [mobileTerminalHistoryPageCapability],
            };
          }
          final fields = request['payload'] as Map<String, Object?>;
          final end = fields['beforeCursor'] as int? ?? 16;
          final start = end - 4;
          return {
            'workspaceId': 'workspace',
            'tabId': 'tab-1',
            'sessionId': 'session-1',
            'window': {
              'instanceId': 3,
              'startCursor': 0,
              'endCursor': 16,
              'cols': 80,
              'rows': 24,
            },
            'startCursor': start,
            'endCursor': end,
            'hasEarlier': start > 0,
            'encoding': 'rawPtyBytes',
            'dataBase64': base64Encode(List.generate(4, (i) => start + i)),
          };
        },
      );
      addTearDown(gateway.dispose);
      final client = await MobileRuntimeClient.connect(gateway.endpoint);
      addTearDown(client.dispose);
      await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
      expect(client.supportsTerminalHistoryPages, isTrue);
      final newest = await client.readTerminalHistoryPage(
        workspaceId: 'workspace',
        tabId: 'tab-1',
        sessionId: 'session-1',
        limitBytes: 4,
      );
      expect(newest.data, [12, 13, 14, 15]);
      final older = await client.readTerminalHistoryPage(
        workspaceId: 'workspace',
        tabId: 'tab-1',
        sessionId: 'session-1',
        previous: newest,
        limitBytes: 4,
      );
      expect(older.data, [8, 9, 10, 11]);
      final requests = gateway.requestsOfType('terminal.historyPage');
      expect(requests, hasLength(2));
      final fields = gateway.payloadOf(requests.last);
      expect(fields['beforeCursor'], 12);
      expect(fields['window'], newest.window.toJson());
      final other = await MobileRuntimeClient.connect(gateway.endpoint);
      addTearDown(other.dispose);
      await other.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
      await expectLater(
        other.readTerminalHistoryPage(
          workspaceId: 'workspace',
          tabId: 'tab-1',
          sessionId: 'session-1',
          previous: newest,
          limitBytes: 4,
        ),
        throwsArgumentError,
      );
      expect(gateway.requestsOfType('terminal.historyPage'), hasLength(2));
    },
  );

  test(
    'ordered attachment retains post-reply frames before UI subscription',
    () async {
      final gateway = await _FakeGateway.start(
        reply: (request) => request['type'] == 'mobile.hello'
            ? {
                'runtimeCapabilities': [
                  mobileTerminalSnapshotPrefixCapability,
                  mobileTerminalOrderedAttachCapability,
                  terminalNamedViewLeaseCapability,
                ],
              }
            : attachment('tab-1'),
        beforeReply: (request) => request['type'] == 'terminal.attach'
            ? [output('already in history')]
            : [],
        afterReply: (request) => request['type'] == 'terminal.attach'
            ? [
                output('early-1'),
                output('unrelated', session: 'session-other'),
                output('early-2'),
              ]
            : [],
      );
      addTearDown(gateway.dispose);
      final client = await MobileRuntimeClient.connect(gateway.endpoint);
      addTearDown(client.dispose);
      await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
      final received = <MobileTerminalOutputEvent>[];
      final transportEvents = <MobileTerminalOutputEvent>[];
      final transportSub = client.terminalOutput.listen(transportEvents.add);
      addTearDown(transportSub.cancel);
      final session = await client.attachTerminalWithViewLease(
        'tab-1',
        viewLeaseId: 'view-1',
      );
      expect(utf8.decode(session.attachment.snapshot), 'history');
      await _waitUntil(() => transportEvents.length == 4);
      expect(session.outputHandoff, isNotNull);
      final sub = session.outputHandoff!.stream.listen(received.add);
      addTearDown(sub.cancel);
      await _waitUntil(() => received.length == 2);
      expect(received.map((event) => utf8.decode(event.data)), [
        'early-1',
        'early-2',
      ]);
      gateway.emit('output', {
        'sessionId': 'session-1',
        'dataBase64': base64Encode(utf8.encode('live')),
      });
      await _waitUntil(() => received.length == 3);
      expect(utf8.decode(received.last.data), 'live');
      await sub.cancel();
      gateway.emit('output', {
        'sessionId': 'session-1',
        'dataBase64': base64Encode(utf8.encode('retired')),
      });
      await _waitUntil(() => transportEvents.length == 6);
      expect(received, hasLength(3));
    },
  );

  test('ordered unclaimed attachment overflow reports a gap instead of silently truncating', () async {
    final gateway = await _FakeGateway.start(
      reply: (request) => request['type'] == 'mobile.hello'
          ? {
              'runtimeCapabilities': [mobileTerminalOrderedAttachCapability],
            }
          : attachment('tab-1'),
      afterReply: (request) => request['type'] == 'terminal.attach'
          ? List.generate(513, (i) => output('frame-$i'))
          : [],
    );
    addTearDown(gateway.dispose);
    final client = await MobileRuntimeClient.connect(gateway.endpoint);
    addTearDown(client.dispose);
    await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
    var wireCount = 0;
    final transportSub = client.terminalOutput.listen((_) => wireCount++);
    addTearDown(transportSub.cancel);
    final session = await client.attachTerminal('tab-1');
    await _waitUntil(() => wireCount == 513);
    await expectLater(session.outputHandoff!.stream.toList(), throwsStateError);
  });

  test('prefix-only Host retains the legacy broadcast contract', () async {
    final gateway = await _FakeGateway.start(
      reply: (request) => request['type'] == 'mobile.hello'
          ? {
              'runtimeCapabilities': [mobileTerminalSnapshotPrefixCapability],
            }
          : attachment('tab-1'),
    );
    addTearDown(gateway.dispose);
    final client = await MobileRuntimeClient.connect(gateway.endpoint);
    addTearDown(client.dispose);
    await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
    expect((await client.attachTerminal('tab-1')).outputHandoff, isNull);
  });

  test(
    'resync replacement is emitted between earlier and later wire frames',
    () async {
      final gateway = await _FakeGateway.start(
        reply: (request) => request['type'] == 'setOutputPaused'
            ? {
                'delta': false,
                'snapshotBase64': base64Encode(utf8.encode('replacement')),
              }
            : {},
        beforeReply: (request) =>
            request['type'] == 'setOutputPaused' ? [output('before')] : [],
        afterReply: (request) => request['type'] == 'setOutputPaused'
            ? [output('after-1'), output('after-2')]
            : [],
      );
      addTearDown(gateway.dispose);
      final client = await MobileRuntimeClient.connect(gateway.endpoint);
      addTearDown(client.dispose);
      final received = <MobileTerminalOutputEvent>[];
      final sub = client.terminalOutput.listen(received.add);
      addTearDown(sub.cancel);
      gateway.emit('outputResyncRequired', {'sessionId': 'session-1'});
      await _waitUntil(() => received.length == 4);
      expect(received.map((event) => utf8.decode(event.data)), [
        'before',
        'replacement',
        'after-1',
        'after-2',
      ]);
      expect(received.map((event) => event.replacesScrollback), [
        false,
        true,
        false,
        false,
      ]);
    },
  );

  for (final advertised in [false, true]) {
    test(
      'terminal snapshot prefix capability and exact reconstruction ($advertised)',
      () async {
        final old = utf8.encode(List.filled(32768, 'abcd').join());
        final suffix = utf8.encode('additional 中文😀');
        final full = [...old, ...suffix];
        var attempts = 0;
        var transmitted = 0;
        final gateway = await _FakeGateway.start(
          reply: (request) {
            if (request['type'] == 'mobile.hello') {
              return {
                'runtimeCapabilities': [
                  terminalNamedViewLeaseCapability,
                  if (advertised) mobileTerminalSnapshotPrefixCapability,
                ],
              };
            }
            if (request['type'] != 'terminal.attach') return {};
            final fields = request['payload'] as Map;
            final proof = fields['snapshotPrefix'] as Map?;
            attempts++;
            final bytes = attempts == 1 ? old : full;
            final accepted = advertised && attempts > 1 && attempts < 4;
            final reused = accepted
                ? (attempts == 2 ? old.length : full.length)
                : 0;
            if (accepted) {
              final expected = attempts == 2 ? old : full;
              expect(proof, {
                'sessionId': 'session-1',
                'cols': 80,
                'rows': 24,
                'bytes': expected.length,
                'sha256': sha256.convert(expected).toString(),
              });
            } else if (!advertised || attempts == 1) {
              expect(proof, isNull);
            }
            final sent = bytes.sublist(reused);
            transmitted += sent.length;
            return {
              'tab': {
                'id': 'tab-1',
                'workspaceId': 'workspace',
                'kind': 'terminal',
                'title': 'Terminal',
                'payload': {'terminalSessionId': 'session-1'},
              },
              'attachment': {
                'sessionId': 'session-1',
                'running': true,
                'created': false,
                'delta': false,
                'snapshotCols': 80,
                'snapshotRows': 24,
                'snapshotBase64': base64Encode(sent),
                if (accepted) 'snapshotReusedBytes': reused,
              },
            };
          },
        );
        addTearDown(gateway.dispose);
        final client = await MobileRuntimeClient.connect(gateway.endpoint);
        addTearDown(client.dispose);
        await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
        final first = await client.attachTerminal('tab-1');
        expect(first.attachment.snapshot, old);
        final before = transmitted;
        final second = await client.attachTerminalWithViewLease(
          'tab-1',
          viewLeaseId: 'view-1',
        );
        expect(second.attachment.snapshot, full);
        if (advertised) {
          final initial = first.attachment.snapshot as TerminalSnapshotBytes;
          final extended = second.attachment.snapshot as TerminalSnapshotBytes;
          expect(extended.debugSharedPrefixBytes(initial), old.length);
          expect(extended.debugChunkCount, 2);
        }
        expect(transmitted - before, advertised ? suffix.length : full.length);
        final third = await client.attachTerminal('tab-1');
        expect(third.attachment.snapshot, full);
        if (advertised) {
          expect(third.attachment.snapshot, same(second.attachment.snapshot));
          expect(transmitted - before, suffix.length);
        }
        // Host rejects the cached prefix, e.g. after the ring trims. A full
        // response replaces it instead of appending any cached bytes.
        expect(
          (await client.attachTerminal('tab-1')).attachment.snapshot,
          full,
        );
      },
    );
  }

  test('snapshot cache retains eight small tabs by recency and rejects unexpected reuse', () async {
    final requests = <String, List<Map?>>{};
    var invalid = false;
    final gateway = await _FakeGateway.start(
      reply: (request) {
        if (request['type'] == 'mobile.hello') {
          return {
            'runtimeCapabilities': [mobileTerminalSnapshotPrefixCapability],
          };
        }
        if (request['type'] != 'terminal.attach') return {};
        final fields = request['payload'] as Map;
        final tab = fields['tabId'] as String;
        requests
            .putIfAbsent(tab, () => [])
            .add(fields['snapshotPrefix'] as Map?);
        return {
          'tab': {
            'id': tab,
            'workspaceId': 'workspace',
            'kind': 'terminal',
            'title': tab,
            'payload': {'terminalSessionId': 'session-$tab'},
          },
          'attachment': {
            'sessionId': 'session-$tab',
            'running': true,
            'created': false,
            'delta': false,
            'snapshotCols': 80,
            'snapshotRows': 24,
            'snapshotBase64': base64Encode(utf8.encode('complete $tab')),
            if (invalid) 'snapshotReusedBytes': 9999999,
          },
        };
      },
    );
    addTearDown(gateway.dispose);
    final client = await MobileRuntimeClient.connect(gateway.endpoint);
    addTearDown(client.dispose);
    await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
    for (final tab in [
      'a',
      'b',
      'c',
      'd',
      'e',
      'f',
      'g',
      'h',
      'a',
      'i',
      'b',
      'a',
    ]) {
      expect(
        utf8.decode((await client.attachTerminal(tab)).attachment.snapshot),
        'complete $tab',
      );
    }
    expect(requests['a'], [null, isNotNull, isNotNull]);
    expect(requests['b'], [null, null]); // oldest after revisiting a
    invalid = true;
    await expectLater(client.attachTerminal('a'), throwsFormatException);
    expect(requests['a']!.last, isNotNull);
    invalid = false;
    expect(
      utf8.decode((await client.attachTerminal('a')).attachment.snapshot),
      'complete a',
    );
    expect(requests['a']!.last, isNull);
  });

  for (final replacement in [false, true]) {
    test(
      'raw LRU counts live and replacement growth (replacement=$replacement)',
      () async {
        final histories = {
          for (final tab in ['a', 'b', 'c', 'd']) tab: tab * (2 * 1024 * 1024),
        };
        final requests = <String, List<Map?>>{};
        final gateway = await _FakeGateway.start(
          reply: (request) {
            if (request['type'] == 'mobile.hello') {
              return {
                'runtimeCapabilities': [
                  mobileTerminalSnapshotPrefixCapability,
                  mobileTerminalOrderedAttachCapability,
                ],
              };
            }
            final fields = request['payload'] as Map;
            if (request['type'] == 'setOutputPaused') {
              return {
                'delta': false,
                'snapshotBase64': base64Encode(utf8.encode(histories['d']!)),
                'snapshotCols': 80,
                'snapshotRows': 24,
              };
            }
            if (request['type'] != 'terminal.attach') return {};
            final tab = fields['tabId'] as String;
            final proof = fields['snapshotPrefix'] as Map?;
            requests.putIfAbsent(tab, () => []).add(proof);
            final bytes = utf8.encode(histories[tab]!);
            final reused = proof?['bytes'];
            final accepted =
                reused is int &&
                reused <= bytes.length &&
                proof?['sha256'] ==
                    sha256.convert(bytes.sublist(0, reused)).toString();
            return {
              'tab': {
                'id': tab,
                'workspaceId': 'workspace',
                'kind': 'terminal',
                'title': tab,
                'payload': {'terminalSessionId': 'session-$tab'},
              },
              'attachment': {
                'sessionId': 'session-$tab',
                'running': true,
                'created': false,
                'delta': false,
                'snapshotCols': 80,
                'snapshotRows': 24,
                'snapshotBase64': base64Encode(
                  accepted ? bytes.sublist(reused) : bytes,
                ),
                if (accepted) 'snapshotReusedBytes': reused,
              },
            };
          },
        );
        addTearDown(gateway.dispose);
        final client = await MobileRuntimeClient.connect(gateway.endpoint);
        addTearDown(client.dispose);
        await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
        Future<void> attach(String id) async {
          final session = await client.attachTerminal(id);
          expect(session.attachment.snapshot.length, histories[id]!.length);
          expect(
            session.attachment.snapshot.first,
            histories[id]!.codeUnitAt(0),
          );
          expect(
            session.attachment.snapshot.last,
            histories[id]!.codeUnitAt(histories[id]!.length - 1),
          );
          session.outputHandoff?.discard();
        }

        for (final tab in ['a', 'b', 'c', 'd']) {
          await attach(tab);
        }
        var received = 0;
        final sub = client.terminalOutput.listen((_) => received++);
        addTearDown(sub.cancel);
        histories['d'] = "${histories['d']}delta";
        if (replacement) {
          gateway.emit('outputResyncRequired', {'sessionId': 'session-d'});
        } else {
          gateway.emit(
            'output',
            output('delta', session: 'session-d')['payload']!
                as Map<String, Object?>,
          );
        }
        await _waitUntil(() => received == 1);
        // Growth beyond the exact 8 MiB aggregate evicts a, not the new d.
        await attach('d');
        expect(requests['d']!.last?['bytes'], histories['d']!.length);
        await attach('b');
        expect(requests['b']!.last, isNotNull);
        await attach('a');
        expect(requests['a'], [null, null]);
      },
    );
  }

  test('negotiated six MiB snapshot reuses verified bytes with only a small suffix', () async {
    final history = 'a' * (6 * 1024 * 1024);
    final proofs = <Map?>[];
    final gateway = await _FakeGateway.start(
      reply: (request) {
        if (request['type'] == 'mobile.hello') {
          return {
            'runtimeCapabilities': [
              mobileTerminalSnapshotPrefixCapability,
              mobileTerminalLargeSnapshotPrefixCapability,
              mobileTerminalOrderedAttachCapability,
            ],
          };
        }
        if (request['type'] != 'terminal.attach') return {};
        final proof = (request['payload'] as Map)['snapshotPrefix'] as Map?;
        proofs.add(proof);
        final response = attachment(
          'tab-1',
          snapshot: proof == null ? history : 'tail',
        );
        if (proof != null) {
          expect(proof['largeSnapshotV1'], true);
          expect(proof['bytes'], history.length);
          expect(
            proof['sha256'],
            sha256.convert(utf8.encode(history)).toString(),
          );
          (response['attachment'] as Map)['snapshotReusedBytes'] =
              history.length;
        }
        return response;
      },
    );
    addTearDown(gateway.dispose);
    final client = await MobileRuntimeClient.connect(gateway.endpoint);
    addTearDown(client.dispose);
    await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
    final first = await client.attachTerminal('tab-1');
    expect(first.attachment.snapshot.length, history.length);
    first.outputHandoff?.discard();
    final second = await client.attachTerminal('tab-1');
    expect(second.attachment.snapshot.length, history.length + 4);
    expect(
      second.attachment.snapshot.sublist(history.length),
      utf8.encode('tail'),
    );
    expect(proofs, hasLength(2));
    expect(proofs.first, isNull);
    final shared = (second.attachment.snapshot as TerminalSnapshotBytes)
        .debugSharedPrefixBytes(
          first.attachment.snapshot as TerminalSnapshotBytes,
        );
    expect(shared, history.length);
    second.outputHandoff?.discard();
  });

  test('memory pressure clears retention but does not break in-flight prefix reconstruction', () async {
    final history = 'a' * (TerminalSnapshotBytes.workerThreshold + 1);
    final proofs = <Map?>[];
    final gateway = await _FakeGateway.start(
      reply: (request) {
        if (request['type'] == 'mobile.hello') {
          return {
            'runtimeCapabilities': [mobileTerminalSnapshotPrefixCapability],
          };
        }
        if (request['type'] != 'terminal.attach') return {};
        final proof = (request['payload'] as Map)['snapshotPrefix'] as Map?;
        proofs.add(proof);
        final response = attachment(
          'tab-1',
          snapshot: proof == null ? history : 'tail',
        );
        if (proof != null) {
          expect(proof['bytes'], history.length);
          expect(
            proof['sha256'],
            sha256.convert(utf8.encode(history)).toString(),
          );
          (response['attachment'] as Map)['snapshotReusedBytes'] =
              history.length;
        }
        return response;
      },
    );
    addTearDown(gateway.dispose);
    final client = await MobileRuntimeClient.connect(gateway.endpoint);
    addTearDown(client.dispose);
    await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
    await client.attachTerminal('tab-1');
    final pending = client.attachTerminal('tab-1');
    client.discardTerminalSnapshotCache();
    final reconstructed = await pending;
    expect(utf8.decode(reconstructed.attachment.snapshot), '${history}tail');
    expect(client.isConnectionUsable, isTrue);
    final next = await client.attachTerminal('tab-1');
    expect(utf8.decode(next.attachment.snapshot), history);
    expect(proofs, [null, isNotNull, null]);
  });

  for (final ordered in [false, true]) {
    test(
      'reuse received live history with ordered capability ($ordered)',
      () async {
        final initial = 'h' * (128 * 1024);
        // Include complex TUI controls: raw history proof must not depend on
        // whether the phone can safely retain the parsed emulator.
        final live = '\x1b[?1049h\x1b[2J${'x' * (64 * 1024)}\x1b[?1049l';
        const missed = 'new output';
        var history = initial;
        var transmitted = 0;
        final proofs = <Map?>[];
        final gateway = await _FakeGateway.start(
          reply: (request) {
            if (request['type'] == 'mobile.hello') {
              return {
                'runtimeCapabilities': [
                  mobileTerminalSnapshotPrefixCapability,
                  if (ordered) mobileTerminalOrderedAttachCapability,
                ],
              };
            }
            if (request['type'] == 'setOutputPaused') {
              return {
                'delta': false,
                'snapshotBase64': base64Encode(utf8.encode(history)),
                'snapshotCols': 80,
                'snapshotRows': 24,
              };
            }
            if (request['type'] != 'terminal.attach') return {};
            final proof = (request['payload'] as Map)['snapshotPrefix'] as Map?;
            proofs.add(proof);
            final bytes = utf8.encode(history);
            var reused = 0;
            final count = proof?['bytes'];
            if (count is int &&
                count <= bytes.length &&
                proof?['sha256'] ==
                    sha256.convert(bytes.sublist(0, count)).toString()) {
              reused = count;
            }
            final sent = bytes.sublist(reused);
            transmitted += sent.length;
            final response = attachment('tab-1');
            final fields = response['attachment'] as Map<String, Object?>;
            fields['snapshotBase64'] = base64Encode(sent);
            if (reused > 0) fields['snapshotReusedBytes'] = reused;
            return response;
          },
        );
        addTearDown(gateway.dispose);
        final client = await MobileRuntimeClient.connect(gateway.endpoint);
        addTearDown(client.dispose);
        await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
        var received = 0;
        final sub = client.terminalOutput.listen((_) => received++);
        addTearDown(sub.cancel);
        Future<void> attach() async {
          final session = await client.attachTerminal('tab-1');
          expect(session.attachment.snapshot, utf8.encode(history));
          session.outputHandoff?.discard();
        }

        await attach();
        final before = transmitted;
        gateway.emit(
          'output',
          output(live)['payload']! as Map<String, Object?>,
        );
        // Another session's bytes must not contaminate the candidate.
        gateway.emit(
          'output',
          output('other', session: 'other-session')['payload']!
              as Map<String, Object?>,
        );
        await _waitUntil(() => received == 2);
        await client.detachTerminal('session-1');
        history += '$live$missed';
        await attach();
        final oldPrefix = ordered ? '$initial$live' : initial;
        expect(proofs.last?['bytes'], utf8.encode(oldPrefix).length);
        expect(
          proofs.last?['sha256'],
          sha256.convert(utf8.encode(oldPrefix)).toString(),
        );
        expect(
          transmitted - before,
          utf8.encode(ordered ? missed : '$live$missed').length,
        );

        // Resync discards the old candidate, then extends the replacement.
        history = 'replacement history';
        gateway.emit('outputResyncRequired', {'sessionId': 'session-1'});
        await _waitUntil(() => received == 3);
        gateway.emit(
          'output',
          output(' tail')['payload']! as Map<String, Object?>,
        );
        await _waitUntil(() => received == 4);
        history += ' tail';
        final beforeResyncAttach = transmitted;
        await attach();
        expect(
          transmitted - beforeResyncAttach,
          ordered ? 0 : utf8.encode(history).length,
        );

        // A missed or duplicated frame never splices invalid bytes into the
        // display: the Host rejects the mismatched digest and sends full data.
        gateway.emit(
          'output',
          output('duplicate')['payload']! as Map<String, Object?>,
        );
        await _waitUntil(() => received == 5);
        history += ' different';
        final beforeFallback = transmitted;
        await attach();
        expect(
          transmitted - beforeFallback,
          ordered ? utf8.encode(history).length : ' different'.length,
        );
        await client.terminateSession('session-1');
        await attach();
        expect(proofs.last, isNull);
      },
    );
  }

  test(
    'live prefix stops at the byte budget and reauthentication clears it',
    () async {
      final initial = 'x' * (4 * 1024 * 1024 - 8);
      final bytes = utf8.encode(initial);
      var history = initial;
      final proofs = <Map?>[];
      final gateway = await _FakeGateway.start(
        reply: (request) {
          if (request['type'] == 'mobile.hello') {
            return {
              'runtimeCapabilities': [
                mobileTerminalSnapshotPrefixCapability,
                mobileTerminalOrderedAttachCapability,
              ],
            };
          }
          if (request['type'] != 'terminal.attach') return {};
          proofs.add((request['payload'] as Map)['snapshotPrefix'] as Map?);
          return attachment('tab-1', snapshot: history);
        },
      );
      addTearDown(gateway.dispose);
      final client = await MobileRuntimeClient.connect(gateway.endpoint);
      addTearDown(client.dispose);
      await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
      var received = 0;
      final sub = client.terminalOutput.listen((_) => received++);
      addTearDown(sub.cancel);
      final first = await client.attachTerminal('tab-1');
      expect(first.attachment.snapshot.length, bytes.length);
      first.outputHandoff?.discard();
      gateway.emit(
        'output',
        output('overflow-frame')['payload']! as Map<String, Object?>,
      );
      gateway.emit('output', output('z')['payload']! as Map<String, Object?>);
      await _waitUntil(() => received == 2);
      history = 'trimmed history';
      final second = await client.attachTerminal('tab-1');
      expect(proofs.last?['bytes'], bytes.length);
      expect(proofs.last?['sha256'], sha256.convert(bytes).toString());
      expect(second.attachment.snapshot, utf8.encode(history));
      second.outputHandoff?.discard();
      await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
      final third = await client.attachTerminal('tab-1');
      expect(proofs.last, isNull);
      expect(third.attachment.snapshot, utf8.encode(history));
      third.outputHandoff?.discard();
    },
  );

  test(
    'a replacement connection reuses the closed socket snapshot proof',
    () async {
      final proofs = <Map?>[];
      final gateway = await _FakeGateway.start(
        reply: (request) {
          if (request['type'] == 'mobile.hello') {
            return {
              'runtimeCapabilities': [
                mobileTerminalSnapshotPrefixCapability,
                mobileTerminalOrderedAttachCapability,
              ],
            };
          }
          if (request['type'] != 'terminal.attach') return {};
          proofs.add((request['payload'] as Map)['snapshotPrefix'] as Map?);
          return attachment('tab-1', snapshot: 'history');
        },
      );
      addTearDown(gateway.dispose);
      final first = await MobileRuntimeClient.connect(gateway.endpoint);
      await first.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
      final attached = await first.attachTerminal('tab-1');
      attached.outputHandoff?.discard();
      expect(proofs, [null]);
      final retained = first.detachTerminalSnapshotRetention();
      expect(retained, isNotNull);
      await first.dispose();

      final second = await MobileRuntimeClient.connect(gateway.endpoint);
      addTearDown(second.dispose);
      await second.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
      second.installTerminalSnapshotRetention(retained);
      final resumed = await second.attachTerminal('tab-1');
      resumed.outputHandoff?.discard();
      expect(proofs, hasLength(2));
      expect(proofs.last?['bytes'], utf8.encode('history').length);
      expect(utf8.decode(resumed.attachment.snapshot), 'history');
    },
  );

  test('reauthentication aborts a large in-flight snapshot proof', () async {
    final history = 'a' * (TerminalSnapshotBytes.workerThreshold + 1);
    final proofs = <Map?>[];
    final gateway = await _FakeGateway.start(
      reply: (request) {
        if (request['type'] == 'mobile.hello') {
          return {
            'runtimeCapabilities': [mobileTerminalSnapshotPrefixCapability],
          };
        }
        if (request['type'] != 'terminal.attach') return {};
        proofs.add((request['payload'] as Map)['snapshotPrefix'] as Map?);
        return attachment('tab-1', snapshot: history);
      },
    );
    addTearDown(gateway.dispose);
    final client = await MobileRuntimeClient.connect(gateway.endpoint);
    addTearDown(client.dispose);
    await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
    await client.attachTerminal('tab-1');
    final pending = client.attachTerminal('tab-1');
    final rejected = expectLater(pending, throwsStateError);
    await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
    await rejected;
    expect(proofs, [null], reason: 'old-scope proof never reaches the wire');
    final current = await client.attachTerminal('tab-1');
    expect(utf8.decode(current.attachment.snapshot), history);
    expect(proofs, [null, null]);
  });

  test('Terminal restart is capability gated and forwards the tab', () async {
    final gateway = await _FakeGateway.start(
      reply: (request) {
        if (request['type'] == 'mobile.hello') {
          return <String, Object?>{
            'runtimeCapabilities': <String>[terminalRestartCapability],
          };
        }
        return <String, Object?>{
          'tab': <String, Object?>{
            'id': 'tab-1',
            'workspaceId': 'workspace-1',
            'kind': 'terminal',
            'title': 'Terminal',
            'payload': <String, Object?>{'terminalSessionId': 'session-1'},
          },
          'attachment': <String, Object?>{
            'sessionId': 'session-1',
            'created': true,
            'running': true,
            'snapshotBase64': '',
          },
        };
      },
    );
    addTearDown(gateway.dispose);
    final client = await MobileRuntimeClient.connect(gateway.endpoint);
    addTearDown(client.dispose);

    expect(client.supportsTerminalRestart, isFalse);
    await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
    expect(client.supportsTerminalRestart, isTrue);

    final session = await client.restartTerminal(
      'tab-1',
      sessionId: 'session-1',
      cols: 100,
      rows: 30,
    );

    expect(session.attachment.created, isTrue);
    final request = gateway.requestsOfType('terminal.restart').single;
    expect(gateway.payloadOf(request), <String, Object?>{
      'tabId': 'tab-1',
      'sessionId': 'session-1',
      'cols': 100,
      'rows': 30,
    });
  });

  group('Terminal input', () {
    test(
      'Feature detects deferred terminal input during the handshake',
      () async {
        final gateway = await _FakeGateway.start(
          reply: (_) => <String, Object?>{
            'runtimeCapabilities': <String>[terminalDeferredInputCapability],
          },
        );
        addTearDown(gateway.dispose);
        final client = await MobileRuntimeClient.connect(gateway.endpoint);
        addTearDown(client.dispose);

        expect(client.supportsDeferredTerminalInput, isFalse);
        await client.authenticate(deviceId: 'device-1', deviceToken: 'token-1');
        expect(client.supportsDeferredTerminalInput, isTrue);
      },
    );

    test('Write forwards the flags and omits them when false', () async {
      final gateway = await _FakeGateway.start(
        reply: (_) => const <String, Object?>{},
      );
      addTearDown(gateway.dispose);
      final client = await MobileRuntimeClient.connect(gateway.endpoint);
      addTearDown(client.dispose);

      await client.writeTerminal('session-1', utf8.encode('ls'));
      await client.writeTerminal(
        'session-1',
        utf8.encode('first\nsecond'),
        bracketedPaste: true,
        deferredEnter: true,
      );

      final writes = gateway.requestsOfType('write');
      expect(writes, hasLength(2));
      // An older host must keep seeing exactly the payload it sees today.
      expect(
        gateway.payloadOf(writes.first).containsKey('bracketedPaste'),
        isFalse,
      );
      expect(
        gateway.payloadOf(writes.first).containsKey('deferredEnter'),
        isFalse,
      );
      expect(gateway.payloadOf(writes.last)['bracketedPaste'], isTrue);
      expect(gateway.payloadOf(writes.last)['deferredEnter'], isTrue);
    });

    test(
      'An empty write still reaches the host when the Enter is deferred',
      () async {
        final gateway = await _FakeGateway.start(
          reply: (_) => const <String, Object?>{},
        );
        addTearDown(gateway.dispose);
        final client = await MobileRuntimeClient.connect(gateway.endpoint);
        addTearDown(client.dispose);

        await client.writeTerminal('session-1', const <int>[]);
        expect(gateway.requestsOfType('write'), isEmpty);

        await client.writeTerminal(
          'session-1',
          const <int>[],
          deferredEnter: true,
        );
        expect(gateway.requestsOfType('write'), hasLength(1));
      },
    );
  });

  group('Output resync', () {
    test('Repeated asks produce exactly one resume request', () async {
      final gateway = await _FakeGateway.start(
        reply: (_) => const <String, Object?>{'delta': true, 'resumed': true},
      );
      addTearDown(gateway.dispose);
      final client = await MobileRuntimeClient.connect(gateway.endpoint);
      addTearDown(client.dispose);
      final received = <MobileTerminalOutputEvent>[];
      final outputSub = client.terminalOutput.listen(received.add);
      addTearDown(outputSub.cancel);

      // The host re-arms this ask every few milliseconds until it sees the
      // resume, so the answer has to collapse to one request in flight.
      for (var attempt = 0; attempt < 5; attempt++) {
        gateway.emit('outputResyncRequired', <String, Object?>{
          'sessionId': 'session-1',
        });
      }
      // All five asks are on the wire before any reply can come back, so the
      // resume that does go out is provably still in flight for the other four.
      await _waitUntil(
        () => gateway.requestsOfType('setOutputPaused').isNotEmpty,
      );
      await pumpEventQueue();

      final resumes = gateway.requestsOfType('setOutputPaused');
      expect(resumes, hasLength(1));
      expect(gateway.payloadOf(resumes.single), <String, Object?>{
        'sessionId': 'session-1',
        'paused': false,
      });
      // A delta resume needs nothing locally: the host already pushed the
      // missed bytes down the terminal lane.
      expect(received, isEmpty);
    });

    test('A snapshot answer replaces the scrollback', () async {
      final gateway = await _FakeGateway.start(
        reply: (_) => <String, Object?>{
          'delta': false,
          'snapshotBase64': base64Encode(utf8.encode('restored')),
        },
      );
      addTearDown(gateway.dispose);
      final client = await MobileRuntimeClient.connect(gateway.endpoint);
      addTearDown(client.dispose);
      final received = <MobileTerminalOutputEvent>[];
      final outputSub = client.terminalOutput.listen(received.add);
      addTearDown(outputSub.cancel);

      gateway.emit('outputResyncRequired', <String, Object?>{
        'sessionId': 'session-1',
      });
      // Wait for the snapshot event itself: pumpEventQueue alone can finish
      // before the fake gateway round-trip delivers the resume reply.
      await _waitUntil(() => received.length == 1);

      expect(received, hasLength(1));
      expect(received.single.sessionId, 'session-1');
      expect(received.single.replacesScrollback, isTrue);
      expect(utf8.decode(received.single.data), 'restored');
    });

    test('A later ask for the same session is answered again', () async {
      // A snapshot answer, so each completed resync has an observable effect to
      // wait on: waiting on the request alone would race the socket round trip
      // and could deduplicate the second ask against a still-pending first.
      final gateway = await _FakeGateway.start(
        reply: (_) => <String, Object?>{
          'delta': false,
          'snapshotBase64': base64Encode(utf8.encode('restored')),
        },
      );
      addTearDown(gateway.dispose);
      final client = await MobileRuntimeClient.connect(gateway.endpoint);
      addTearDown(client.dispose);
      final received = <MobileTerminalOutputEvent>[];
      final outputSub = client.terminalOutput.listen(received.add);
      addTearDown(outputSub.cancel);

      gateway.emit('outputResyncRequired', <String, Object?>{
        'sessionId': 'session-1',
      });
      await _waitUntil(() => received.length == 1);
      gateway.emit('outputResyncRequired', <String, Object?>{
        'sessionId': 'session-1',
      });
      await _waitUntil(() => received.length == 2);

      // The in-flight entry is released on completion, so a later pause is
      // recoverable too rather than the client answering only the first one.
      expect(gateway.requestsOfType('setOutputPaused'), hasLength(2));
    });
  });

  group('Output paused on purpose', () {
    test('missed output is marked and ends at the reply', () async {
      final gateway = await _FakeGateway.start(
        reply: (_) => const <String, Object?>{'delta': true, 'resumed': true},
        beforeReply: (request) =>
            (request['payload'] as Map?)?['paused'] == false
            ? [output('missed')]
            : [],
        afterReply: (request) =>
            (request['payload'] as Map?)?['paused'] == false
            ? [output('live')]
            : [],
      );
      addTearDown(gateway.dispose);
      final client = await MobileRuntimeClient.connect(gateway.endpoint);
      addTearDown(client.dispose);
      final received = <MobileTerminalOutputEvent>[];
      final outputSub = client.terminalOutput.listen(received.add);
      addTearDown(outputSub.cancel);

      await client.setTerminalOutputPaused('session-1', true);
      await client.setTerminalOutputPaused('session-1', false);
      await _waitUntil(() => received.length == 2);
      expect(
        [for (final e in received) (utf8.decode(e.data), e.catchesUp)],
        [('missed', true), ('live', false)],
      );
    });

    test('the Host marks old output that comes after the reply', () async {
      Map<String, Object?> catchUp(bool active) => {
        'event': 'outputCatchUp',
        'payload': {'sessionId': 'session-1', 'active': active},
      };
      final gateway = await _FakeGateway.start(
        reply: (_) => const <String, Object?>{'delta': true, 'resumed': false},
        beforeReply: (_) => [catchUp(true), output('first')],
        afterReply: (_) => [
          output('second'),
          output('other', session: 'session-2'),
          catchUp(false),
          output('live'),
        ],
      );
      addTearDown(gateway.dispose);
      final client = await MobileRuntimeClient.connect(gateway.endpoint);
      addTearDown(client.dispose);
      final received = <MobileTerminalOutputEvent>[];
      final outputSub = client.terminalOutput.listen(received.add);
      addTearDown(outputSub.cancel);

      await client.setTerminalOutputPaused('session-1', false);
      await _waitUntil(() => received.length == 4);
      expect(
        [for (final e in received) (utf8.decode(e.data), e.catchesUp)],
        [('first', true), ('second', true), ('other', false), ('live', false)],
      );
    });

    test('a snapshot ends what the Host marked as old', () async {
      final gateway = await _FakeGateway.start(
        reply: (_) => <String, Object?>{
          'delta': false,
          'snapshotBase64': base64Encode(utf8.encode('restored')),
        },
        beforeReply: (_) => [
          {
            'event': 'outputCatchUp',
            'payload': {'sessionId': 'session-1', 'active': true},
          },
        ],
        afterReply: (_) => [output('live')],
      );
      addTearDown(gateway.dispose);
      final client = await MobileRuntimeClient.connect(gateway.endpoint);
      addTearDown(client.dispose);
      final received = <MobileTerminalOutputEvent>[];
      final outputSub = client.terminalOutput.listen(received.add);
      addTearDown(outputSub.cancel);

      await client.setTerminalOutputPaused('session-1', false);
      await _waitUntil(() => received.length == 2);
      expect(received.first.replacesScrollback, isTrue);
      expect(utf8.decode(received.last.data), 'live');
      expect(received.last.catchesUp, isFalse);
    });

    test('a late ask of the Host does not end the pause', () async {
      final gateway = await _FakeGateway.start(
        reply: (_) => const <String, Object?>{'delta': true, 'resumed': true},
      );
      addTearDown(gateway.dispose);
      final client = await MobileRuntimeClient.connect(gateway.endpoint);
      addTearDown(client.dispose);
      final asks = <MobileRuntimeEvent>[];
      final eventSub = client.events.listen(asks.add);
      addTearDown(eventSub.cancel);
      List<Object?> sent() => [
        for (final request in gateway.requestsOfType('setOutputPaused'))
          gateway.payloadOf(request)['paused'],
      ];

      await client.setTerminalOutputPaused('session-1', true);
      gateway.emit('outputResyncRequired', {'sessionId': 'session-1'});
      await _waitUntil(() => asks.length == 1);
      await pumpEventQueue();
      expect(sent(), [true]);

      // The Host forgets the pause with the attachment, and so must this.
      await client.detachTerminal('session-1');
      gateway.emit('outputResyncRequired', {'sessionId': 'session-1'});
      await _waitUntil(() => sent().length == 2);
      expect(sent(), [true, false]);
    });
  });

  test('A closed socket ends both streams', () async {
    final gateway = await _FakeGateway.start(
      reply: (_) => const <String, Object?>{},
    );
    addTearDown(gateway.dispose);
    final client = await MobileRuntimeClient.connect(gateway.endpoint);
    addTearDown(client.dispose);
    var eventsDone = false;
    var outputDone = false;
    final eventsSub = client.events.listen(
      (_) {},
      onDone: () => eventsDone = true,
    );
    final outputSub = client.terminalOutput.listen(
      (_) {},
      onDone: () => outputDone = true,
    );
    addTearDown(eventsSub.cancel);
    addTearDown(outputSub.cancel);

    await gateway.closeSockets();
    await _waitUntil(() => eventsDone && outputDone);

    // Otherwise a dead socket is indistinguishable from an idle terminal.
    expect(eventsDone, isTrue);
    expect(outputDone, isTrue);
  });
}
