import 'dart:async';

import 'package:alera_mobile/src/app/lifecycle/app_lifecycle_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_reachability.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_session_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_tab_session.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/controlled_app_lifecycle.dart';
import 'support/fake_terminal_client.dart';

void main() {
  test(
    'concurrent explicit reconnects share one attach and foreground probe',
    () async {
      final client = FakeTerminalClient()
        ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal 1')];
      final lifecycle = ControlledAppLifecycle(.resumed);
      var connections = 0;
      final gate = Completer<void>();
      final container = ProviderContainer(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async {
            connections++;
            if (connections > 1) await gate.future;
            return client;
          }),
          appLifecycleControllerProvider.overrideWith(() => lifecycle),
        ],
      );
      addTearDown(container.dispose);
      addTearDown(client.dispose);
      final provider = terminalSessionControllerProvider('host-1', 'tab-1');
      final sub = container.listen(provider, (_, _) {});
      addTearDown(sub.close);
      await container.read(provider.future);
      final notifier = container.read(provider.notifier);
      final first = notifier.reconnect();
      final second = notifier.reconnect();
      final third = notifier.reconnect();
      await _waitUntil(() => connections == 2);
      lifecycle.setLifecycleState(.inactive);
      lifecycle.setLifecycleState(.resumed);
      await pumpEventQueue();
      expect(client.probeCount, 0);
      gate.complete();
      await Future.wait([first, second, third]);
      expect(connections, 2);
      expect(client.attachments, hasLength(2));
      expect(container.read(provider), isA<AsyncData<TerminalTabSession>>());
      await notifier.reconnect();
      expect(connections, 3);
      expect(client.attachments, hasLength(3));
    },
  );

  test(
    'A late foreground probe failure does not reattach after backgrounding',
    () async {
      final probe = Completer<void>();
      final client = FakeTerminalClient()
        ..tabs = <WorkspaceTabSummary>[
          fakeTab(id: 'tab-1', title: 'Terminal 1'),
        ]
        ..probeCompletion = probe.future;
      final lifecycle = ControlledAppLifecycle(.resumed);
      final container = ProviderContainer(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async => client),
          appLifecycleControllerProvider.overrideWith(() => lifecycle),
        ],
      );
      addTearDown(container.dispose);
      addTearDown(client.dispose);
      container.listen(
        terminalSessionControllerProvider('host-1', 'tab-1'),
        (_, _) {},
      );
      await container.read(
        terminalSessionControllerProvider('host-1', 'tab-1').future,
      );
      lifecycle.setLifecycleState(.inactive);
      lifecycle.setLifecycleState(.resumed);
      await _waitUntil(() => client.probeCount == 1);
      lifecycle.setLifecycleState(.paused);
      probe.completeError(TimeoutException('probe expired'));
      await pumpEventQueue();
      expect(client.attachments, hasLength(1));
      client.probeCompletion = null;
      lifecycle.setLifecycleState(.resumed);
      await _waitUntil(() => client.probeCount == 2);
      expect(client.attachments, hasLength(1));
    },
  );

  test('initial attach never publishes a superseded Host connection', () async {
    final oldGate = Completer<void>();
    final oldClient = FakeTerminalClient()
      ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..attachCompletion = oldGate.future
      ..attachmentSnapshot = [111, 108, 100];
    final newClient = FakeTerminalClient()
      ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..attachmentSnapshot = [110, 101, 119];
    var selected = oldClient;
    final connection = terminalClientProvider('host-1');
    final provider = terminalSessionControllerProvider('host-1', 'tab-1');
    final container = ProviderContainer(
      overrides: [connection.overrideWith((ref) async => selected)],
    );
    addTearDown(container.dispose);
    addTearDown(oldClient.dispose);
    addTearDown(newClient.dispose);
    final published = <TerminalTabSession>[];
    final sub = container.listen(provider, (_, next) {
      if (next case AsyncData(value: final session)) published.add(session);
    });
    addTearDown(sub.close);
    final first = container.read(provider.future);
    await _waitUntil(() => oldClient.attachments.length == 1);
    selected = newClient;
    container.invalidate(connection);
    await container.read(connection.future);
    oldGate.complete();
    final attached = await first;
    expect(attached.replaySource, same(newClient));
    expect(attached.takeSnapshot(), [110, 101, 119]);
    expect(
      published.map((session) => session.replaySource),
      everyElement(same(newClient)),
    );
    expect(oldClient.calls, contains('detach session-tab-1'));
    expect(newClient.attachments, hasLength(1));
  });

  test('Disposing during the initial attach does not bind a driver', () async {
    final attachCompletion = Completer<void>();
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..attachCompletion = attachCompletion.future;
    final container = ProviderContainer(
      overrides: [
        terminalClientProvider('host-1').overrideWith((ref) async => client),
      ],
    );
    addTearDown(container.dispose);
    addTearDown(client.dispose);
    final subscription = container.listen(
      terminalSessionControllerProvider('host-1', 'tab-1'),
      (_, _) {},
    );
    final sessionFuture = container.read(
      terminalSessionControllerProvider('host-1', 'tab-1').future,
    );

    await _waitUntil(() => client.attachments.isNotEmpty);
    subscription.close();
    await pumpEventQueue();
    attachCompletion.complete();

    await sessionFuture;
    await pumpEventQueue();

    expect(client.calls, contains('detach session-tab-1'));
  });

  test('Returning to a tab waits for its retired attachment only', () async {
    final oldAttach = Completer<void>();
    final oldDetach = Completer<void>();
    final client = _DelayedDetachTerminalClient(oldDetach.future)
      ..tabs = [
        fakeTab(id: 'tab-1', title: 'Terminal 1'),
        fakeTab(id: 'tab-2', title: 'Terminal 2'),
      ]
      ..attachCompletion = oldAttach.future;
    final container = ProviderContainer(
      overrides: [
        terminalClientProvider('host-1').overrideWith((ref) async => client),
      ],
    );
    addTearDown(container.dispose);
    addTearDown(client.dispose);
    final firstProvider = terminalSessionControllerProvider('host-1', 'tab-1');
    final secondProvider = terminalSessionControllerProvider('host-1', 'tab-2');
    final oldSubscription = container.listen(firstProvider, (_, _) {});
    final oldSession = container.read(firstProvider.future);
    await _waitUntil(() => client.attachments.length == 1);
    oldSubscription.close();
    await pumpEventQueue();

    client.attachCompletion = null;
    final otherSubscription = container.listen(secondProvider, (_, _) {});
    addTearDown(otherSubscription.close);
    await container.read(secondProvider.future);

    final newSubscription = container.listen(firstProvider, (_, _) {});
    addTearDown(newSubscription.close);
    final newSession = container.read(firstProvider.future);
    await pumpEventQueue();
    expect(client.attachments.map((item) => item.tabId), ['tab-1', 'tab-2']);

    oldAttach.complete();
    await _waitUntil(() => client.calls.contains('detach session-tab-1'));
    expect(client.attachments.map((item) => item.tabId), ['tab-1', 'tab-2']);
    oldDetach.complete();
    await oldSession;
    expect((await newSession).sessionId, 'session-tab-1');
    expect(
      client.calls.where(
        (call) => call == 'attach tab-1' || call == 'detach session-tab-1',
      ),
      ['attach tab-1', 'detach session-tab-1', 'attach tab-1'],
    );
  });

  test(
    'Disposing during recovery does not bind to closed client events',
    () async {
      final client = FakeTerminalClient()
        ..tabs = <WorkspaceTabSummary>[
          fakeTab(id: 'tab-1', title: 'Terminal 1'),
        ];
      final lifecycle = ControlledAppLifecycle(.resumed);
      final container = ProviderContainer(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async => client),
          appLifecycleControllerProvider.overrideWith(() => lifecycle),
        ],
      );
      addTearDown(container.dispose);
      addTearDown(client.dispose);
      final subscription = container.listen(
        terminalSessionControllerProvider('host-1', 'tab-1'),
        (_, _) {},
      );
      await container.read(
        terminalSessionControllerProvider('host-1', 'tab-1').future,
      );

      final attachCompletion = Completer<void>();
      client.attachCompletion = attachCompletion.future;
      // Only a connection that fails its probe still reattaches on resume.
      client.probeError = StateError('connection gone');
      lifecycle.setLifecycleState(.inactive);
      lifecycle.setLifecycleState(.resumed);
      await _waitUntil(() => client.attachments.length == 2);

      subscription.close();
      await pumpEventQueue();
      attachCompletion.complete();
      await _waitUntil(
        () =>
            client.calls
                .where((call) => call == 'detach session-tab-1')
                .length ==
            1,
      );

      await client.dispose();
      await pumpEventQueue();
      expect(
        client.calls.where((call) => call == 'detach session-tab-1'),
        hasLength(1),
      );
    },
  );

  test('A live connection keeps the terminal attached on resume', () async {
    // Reattaching regardless takes the tab through its loading state, which
    // disposes the compose bar and the attachment pick it is waiting on.
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')];
    final lifecycle = ControlledAppLifecycle(.resumed);
    final container = ProviderContainer(
      overrides: [
        terminalClientProvider('host-1').overrideWith((ref) async => client),
        appLifecycleControllerProvider.overrideWith(() => lifecycle),
      ],
    );
    addTearDown(container.dispose);
    addTearDown(client.dispose);
    final subscription = container.listen(
      terminalSessionControllerProvider('host-1', 'tab-1'),
      (_, _) {},
    );
    addTearDown(subscription.close);
    await container.read(
      terminalSessionControllerProvider('host-1', 'tab-1').future,
    );

    lifecycle.setLifecycleState(.inactive);
    lifecycle.setLifecycleState(.resumed);
    await _waitUntil(() => client.probeCount == 1);
    await pumpEventQueue();

    expect(client.attachments, hasLength(1));
    expect(
      container.read(terminalSessionControllerProvider('host-1', 'tab-1')),
      isA<AsyncData<TerminalTabSession>>(),
    );
  });

  test('A retryable host loss keeps the visible terminal until the replacement attaches', () async {
    final first = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')];
    final second = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')];
    var phase = 0;
    final container = ProviderContainer(
      overrides: [
        terminalClientProvider('host-1').overrideWith((ref) async {
          if (phase == 1) throw const RuntimeConnectionLost();
          return phase == 0 ? first : second;
        }),
      ],
    );
    addTearDown(container.dispose);
    addTearDown(first.dispose);
    addTearDown(second.dispose);
    final provider = terminalSessionControllerProvider('host-1', 'tab-1');
    final subscription = container.listen(provider, (_, _) {});
    addTearDown(subscription.close);
    await container.read(provider.future);
    expect(first.attachments, hasLength(1));

    phase = 1;
    container.invalidate(terminalClientProvider('host-1'));
    await pumpEventQueue();
    expect(container.read(provider), isA<AsyncData<TerminalTabSession>>());
    expect(second.attachments, isEmpty);

    phase = 2;
    container.invalidate(terminalClientProvider('host-1'));
    await _waitUntil(() => second.attachments.length == 1);
    expect(container.read(provider), isA<AsyncData<TerminalTabSession>>());
    expect(first.attachments, hasLength(1));
  });

  group('An attach that is lost with the network', () {
    test('keeps the last frame and waits for the next connection', () async {
      final clients = [
        for (var i = 0; i < 3; i++)
          FakeTerminalClient()..tabs = [fakeTab(id: 'tab-1', title: 'One')],
      ];
      Object? hostFailure;
      var current = 0;
      final container = ProviderContainer(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async {
            if (hostFailure case final failure?) throw failure;
            return clients[current];
          }),
        ],
      );
      addTearDown(container.dispose);
      for (final client in clients) {
        addTearDown(client.dispose);
      }
      final provider = terminalSessionControllerProvider('host-1', 'tab-1');
      final states = <AsyncValue<TerminalTabSession>>[];
      final subscription = container.listen(
        provider,
        (_, next) => states.add(next),
      );
      addTearDown(subscription.close);
      await container.read(provider.future);
      states.clear();

      final answer = Completer<void>();
      clients[1]
        ..attachCompletion = answer.future
        ..attachErrors.add(const RuntimeConnectionLost());
      current = 1;
      container.invalidate(terminalClientProvider('host-1'));
      await _waitUntil(() => clients[1].attachments.length == 1);
      hostFailure = const RuntimeConnectionLost();
      container.invalidate(terminalClientProvider('host-1'));
      await pumpEventQueue();
      answer.complete();
      await pumpEventQueue();
      expect(container.read(provider), isA<AsyncData<TerminalTabSession>>());

      hostFailure = null;
      current = 2;
      container.invalidate(terminalClientProvider('host-1'));
      await _waitUntil(() => clients[2].attachments.length == 1);
      await pumpEventQueue();
      expect(states, everyElement(isA<AsyncData<TerminalTabSession>>()));
    });

    test('is repeated on a connection that stays', () async {
      final first = FakeTerminalClient()
        ..tabs = [fakeTab(id: 'tab-1', title: 'One')];
      final second = FakeTerminalClient()
        ..tabs = [fakeTab(id: 'tab-1', title: 'One')]
        ..attachErrors.add(TimeoutException('no answer'));
      var client = first;
      final container = ProviderContainer(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async => client),
        ],
      );
      addTearDown(container.dispose);
      addTearDown(first.dispose);
      addTearDown(second.dispose);
      final provider = terminalSessionControllerProvider('host-1', 'tab-1');
      final subscription = container.listen(provider, (_, _) {});
      addTearDown(subscription.close);
      await container.read(provider.future);
      client = second;
      container.invalidate(terminalClientProvider('host-1'));
      await _waitUntil(() => second.attachments.length == 2);
      await pumpEventQueue();
      expect(container.read(provider), isA<AsyncData<TerminalTabSession>>());
      expect(container.read(provider).requireValue.replaySource, same(second));
    });
  });

  test(
    'A lost connection reattaches when the app returns to foreground',
    () async {
      final client = FakeTerminalClient()
        ..tabs = <WorkspaceTabSummary>[
          fakeTab(id: 'tab-1', title: 'Terminal 1'),
        ];
      final lifecycle = ControlledAppLifecycle(.resumed);
      final container = ProviderContainer(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async => client),
          appLifecycleControllerProvider.overrideWith(() => lifecycle),
        ],
      );
      addTearDown(container.dispose);
      addTearDown(client.dispose);
      final subscription = container.listen(
        terminalSessionControllerProvider('host-1', 'tab-1'),
        (_, _) {},
      );
      addTearDown(subscription.close);
      await container.read(
        terminalSessionControllerProvider('host-1', 'tab-1').future,
      );
      final notifier = container.read(
        terminalSessionControllerProvider('host-1', 'tab-1').notifier,
      );
      await notifier.resize(48, 22);
      final foregroundAttach = Completer<void>();
      client.attachCompletion = foregroundAttach.future;
      client.probeError = StateError('connection gone');

      lifecycle.setLifecycleState(.inactive);
      expect(client.attachments, hasLength(1));
      lifecycle.setLifecycleState(.resumed);
      await _waitUntil(() => client.attachments.length == 2);

      expect(client.attachments.last, (tabId: 'tab-1', cols: 48, rows: 22));
      expect(
        container.read(terminalSessionControllerProvider('host-1', 'tab-1')),
        isA<AsyncLoading<TerminalTabSession>>().having(
          (value) => value.progress,
          'progress',
          isNull,
        ),
      );
      expect(client.calls, isNot(contains('restart tab-1')));

      foregroundAttach.complete();
      await _waitUntil(
        () => container
            .read(terminalSessionControllerProvider('host-1', 'tab-1'))
            .hasValue,
      );
    },
  );

  test('Stale terminal write reattaches and retries once', () async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')];
    final container = ProviderContainer(
      overrides: [
        terminalClientProvider('host-1').overrideWith((ref) async => client),
      ],
    );
    addTearDown(container.dispose);
    addTearDown(client.dispose);
    final subscription = container.listen(
      terminalSessionControllerProvider('host-1', 'tab-1'),
      (_, _) {},
    );
    addTearDown(subscription.close);
    await container.read(
      terminalSessionControllerProvider('host-1', 'tab-1').future,
    );
    final notifier = container.read(
      terminalSessionControllerProvider('host-1', 'tab-1').notifier,
    );
    await notifier.resize(48, 22);
    client.writeErrors.add(
      StateError('Terminal session is not attached: session-tab-1'),
    );

    await notifier.write(<int>[1, 2]);

    expect(client.attachments, hasLength(2));
    expect(client.attachments.last, (tabId: 'tab-1', cols: 48, rows: 22));
    expect(
      client.calls.where((call) => call.startsWith('write session-tab-1')),
      hasLength(2),
    );
    expect(client.writes, <List<int>>[
      <int>[1, 2],
    ]);
    expect(
      container.read(terminalSessionControllerProvider('host-1', 'tab-1')),
      isA<AsyncData<TerminalTabSession>>(),
    );
  });

  test(
    'Stale terminal resize reattaches with the requested dimensions',
    () async {
      final client = FakeTerminalClient()
        ..tabs = <WorkspaceTabSummary>[
          fakeTab(id: 'tab-1', title: 'Terminal 1'),
        ]
        ..resizeErrors.add(
          StateError('Terminal session is not attached: session-tab-1'),
        );
      final container = ProviderContainer(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async => client),
        ],
      );
      addTearDown(container.dispose);
      addTearDown(client.dispose);
      final subscription = container.listen(
        terminalSessionControllerProvider('host-1', 'tab-1'),
        (_, _) {},
      );
      addTearDown(subscription.close);
      await container.read(
        terminalSessionControllerProvider('host-1', 'tab-1').future,
      );
      final notifier = container.read(
        terminalSessionControllerProvider('host-1', 'tab-1').notifier,
      );

      await notifier.resize(48, 22);

      expect(client.attachments, hasLength(2));
      expect(client.attachments.last, (tabId: 'tab-1', cols: 48, rows: 22));
      expect(
        client.calls.where((call) => call == 'resize session-tab-1 48 22'),
        hasLength(2),
      );
    },
  );

  test('Late stale writes reuse a completed attachment recovery', () async {
    final client = _DelayedWriteTerminalClient()
      ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal 1')];
    final container = ProviderContainer(
      overrides: [
        terminalClientProvider('host-1').overrideWith((ref) async => client),
      ],
    );
    addTearDown(container.dispose);
    addTearDown(client.dispose);
    final provider = terminalSessionControllerProvider('host-1', 'tab-1');
    final subscription = container.listen(provider, (_, _) {});
    addTearDown(subscription.close);
    await container.read(provider.future);
    final notifier = container.read(provider.notifier);

    final first = notifier.write([1]);
    // Raw keys in the same microtask are now combined. Await the first
    // dispatch (not its acknowledgement) to exercise two distinct batches.
    await _waitUntil(() => client.initialWriteAttempts == 1);
    final second = notifier.write([2]);
    await _waitUntil(() => client.initialWriteAttempts == 2);
    client.firstFailure.complete();
    await first;
    expect(client.attachments, hasLength(2));

    client.secondFailure.complete();
    await second;
    expect(client.attachments, hasLength(2));
    expect(client.writes, [
      [1],
      [2],
    ]);
  });

  test(
    'A late rejected key is never replayed onto a replacement client',
    () async {
      final oldClient = _DelayedWriteTerminalClient()
        ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal 1')];
      final nextClient = FakeTerminalClient()
        ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal 1')];
      FakeTerminalClient selected = oldClient;
      final connection = terminalClientProvider('host-1');
      final provider = terminalSessionControllerProvider('host-1', 'tab-1');
      final container = ProviderContainer(
        overrides: [connection.overrideWith((ref) async => selected)],
      );
      addTearDown(container.dispose);
      addTearDown(oldClient.dispose);
      addTearDown(nextClient.dispose);
      final subscription = container.listen(provider, (_, _) {});
      addTearDown(subscription.close);
      await container.read(provider.future);
      final notifier = container.read(provider.notifier);
      final write = notifier.write([13]);
      final rejected = expectLater(write, throwsStateError);
      await _waitUntil(() => oldClient.initialWriteAttempts == 1);
      selected = nextClient;
      container.invalidate(connection);
      await _waitUntil(
        () => container.read(provider).asData?.value.replaySource == nextClient,
      );
      oldClient.firstFailure.complete();
      await rejected;
      expect(oldClient.attachments, hasLength(1));
      expect(nextClient.attachments, hasLength(1));
      expect(nextClient.writes, isEmpty);
      expect(
        container.read(provider).requireValue.replaySource,
        same(nextClient),
      );
    },
  );

  test('Unrelated terminal write failures still propagate', () async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..writeErrors.add(StateError('write failed'));
    final container = ProviderContainer(
      overrides: [
        terminalClientProvider('host-1').overrideWith((ref) async => client),
      ],
    );
    addTearDown(container.dispose);
    addTearDown(client.dispose);
    final subscription = container.listen(
      terminalSessionControllerProvider('host-1', 'tab-1'),
      (_, _) {},
    );
    addTearDown(subscription.close);
    await container.read(
      terminalSessionControllerProvider('host-1', 'tab-1').future,
    );
    final notifier = container.read(
      terminalSessionControllerProvider('host-1', 'tab-1').notifier,
    );

    await expectLater(
      notifier.write(<int>[1]),
      throwsA(
        isA<StateError>().having(
          (error) => error.message,
          'message',
          'write failed',
        ),
      ),
    );

    expect(client.attachments, hasLength(1));
  });

  test(
    'Disposal during stale-session reattach discards the late result',
    () async {
      final attachCompletion = Completer<void>();
      final client = FakeTerminalClient()
        ..tabs = <WorkspaceTabSummary>[
          fakeTab(id: 'tab-1', title: 'Terminal 1'),
        ]
        ..writeErrors.add(
          StateError('Terminal session is not attached: session-tab-1'),
        );
      final container = ProviderContainer(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async => client),
        ],
      );
      addTearDown(container.dispose);
      addTearDown(client.dispose);
      final subscription = container.listen(
        terminalSessionControllerProvider('host-1', 'tab-1'),
        (_, _) {},
      );
      await container.read(
        terminalSessionControllerProvider('host-1', 'tab-1').future,
      );
      final notifier = container.read(
        terminalSessionControllerProvider('host-1', 'tab-1').notifier,
      );
      client.attachCompletion = attachCompletion.future;

      final write = notifier.write(<int>[1]);
      await _waitUntil(() => client.attachments.length == 2);
      subscription.close();
      await pumpEventQueue();
      attachCompletion.complete();

      await write;
      await _waitUntil(
        () =>
            client.calls
                .where((call) => call == 'detach session-tab-1')
                .length ==
            1,
      );
      await pumpEventQueue();
      expect(
        client.calls.where((call) => call == 'detach session-tab-1'),
        hasLength(1),
      );
      expect(client.writes, isEmpty);
    },
  );
}

class _DelayedDetachTerminalClient extends FakeTerminalClient {
  _DelayedDetachTerminalClient(this.firstDetach);

  final Future<void> firstDetach;
  bool _blocked = false;

  @override
  Future<void> detachTerminal(String sessionId) async {
    await super.detachTerminal(sessionId);
    if (sessionId == 'session-tab-1' && !_blocked) {
      _blocked = true;
      await firstDetach;
    }
  }
}

class _DelayedWriteTerminalClient extends FakeTerminalClient {
  final firstFailure = Completer<void>();
  final secondFailure = Completer<void>();
  int initialWriteAttempts = 0;

  @override
  Future<void> writeTerminal(
    String sessionId,
    List<int> bytes, {
    bool bracketedPaste = false,
    bool deferredEnter = false,
  }) async {
    if (initialWriteAttempts < 2) {
      final failure = initialWriteAttempts++ == 0
          ? firstFailure
          : secondFailure;
      await failure.future;
      throw StateError('Terminal session is not attached: $sessionId');
    }
    return super.writeTerminal(
      sessionId,
      bytes,
      bracketedPaste: bracketedPaste,
      deferredEnter: deferredEnter,
    );
  }
}

Future<void> _waitUntil(bool Function() condition) async {
  final deadline = DateTime.now().add(const Duration(seconds: 5));
  while (!condition()) {
    if (DateTime.now().isAfter(deadline)) {
      throw TimeoutException('Condition was not reached.');
    }
    await Future.pause(const Duration(milliseconds: 10));
  }
}
