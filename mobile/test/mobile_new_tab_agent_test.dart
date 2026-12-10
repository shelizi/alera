import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/application/mobile_pending_agent_opens.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_tab_view.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import 'support/fake_terminal_client.dart';

const _installed = MobileAgentTerminalChoice(
  id: 'claude',
  name: 'Claude Code',
  agentType: 'claude',
  kind: MobileAgentTerminalKind.installed,
);
const _profile = MobileAgentTerminalChoice(
  id: 'custom-profile',
  name: 'Review Profile',
  agentType: 'codex',
  kind: MobileAgentTerminalKind.profile,
);
const _catalog = MobileAgentTerminalCatalog(
  installed: [_installed],
  profiles: [_profile],
);

class _ControlledJournal implements MobilePendingAgentOpenStorage {
  MobilePendingAgentOpen? record;
  bool failWrite = false;
  bool failRemove = false;
  Completer<void>? writeGate;

  @override
  Future<MobilePendingAgentOpen?> read(MobileAgentOpenScope scope) async =>
      record;

  @override
  Future<void> write(
    MobileAgentOpenScope scope,
    MobilePendingAgentOpen request,
  ) async {
    await writeGate?.future;
    // The platform can commit a write but report an error to the caller.
    record = MobilePendingAgentOpen.fromJson(request.toJson());
    if (failWrite) throw StateError('Storage write acknowledgement lost');
  }

  @override
  Future<void> remove(MobileAgentOpenScope scope) async {
    if (failRemove) throw StateError('Storage deletion failed');
    record = null;
  }
}

class _AgentClient extends FakeTerminalClient
    implements MobileAgentTerminalClient, MobileAgentTerminalReceiptClient {
  @override
  bool supportsAgentTerminals = true;
  @override
  bool supportsAgentTerminalReceipts = false;
  bool receiptMissing = false;
  int receiptReads = 0;

  @override
  Future<AgentProfileLaunchResult?> findAgentTerminalReceipt({
    required String workspaceId,
    required MobileAgentTerminalChoice choice,
    required String clientMutationId,
  }) async {
    receiptReads++;
    if (receiptMissing) return null;
    final original = opens.where(
      (open) =>
          open.$1 == workspaceId &&
          open.$2.id == choice.id &&
          open.$3 == clientMutationId,
    );
    return original.isEmpty ? null : receipts[clientMutationId];
  }

  int catalogReads = 0;
  int errors = 0;
  bool loseResponse = false;
  String? returnedAgentType;
  Completer<void>? delayedOpen;
  MobileAgentTerminalCatalog catalog = _catalog;
  Completer<MobileAgentTerminalCatalog>? delayedCatalog;
  final opens = <(String, MobileAgentTerminalChoice, String)>[];
  final receipts = <String, AgentProfileLaunchResult>{};

  @override
  Future<MobileAgentTerminalCatalog> listAgentTerminalChoices() async {
    catalogReads++;
    if (errors > 0) {
      errors--;
      throw StateError('catalog offline');
    }
    return delayedCatalog?.future ?? catalog;
  }

  @override
  Future<AgentProfileLaunchResult> openAgentTerminal({
    required String workspaceId,
    required MobileAgentTerminalChoice choice,
    required String clientMutationId,
  }) async {
    opens.add((workspaceId, choice, clientMutationId));
    final result = receipts.putIfAbsent(clientMutationId, () {
      final tabId = 'agent-${receipts.length + 1}';
      tabs = [
        ...tabs,
        fakeTab(id: tabId, title: choice.name, workspaceId: workspaceId),
      ];
      return AgentProfileLaunchResult(
        tabId: tabId,
        agentType: choice.agentType,
      );
    });
    await delayedOpen?.future;
    if (loseResponse) {
      loseResponse = false;
      throw StateError('response lost after create');
    }
    if (returnedAgentType != null) {
      return AgentProfileLaunchResult(
        tabId: result.tabId,
        agentType: returnedAgentType!,
      );
    }
    return result;
  }
}

Future<void> _mount(
  WidgetTester tester,
  _AgentClient client, {
  bool restarting = false,
}) async {
  tester.view.physicalSize = const Size(320, 720);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  if (!restarting) {
    addTearDown(client.dispose);
    client.tabs = [fakeTab(id: 'first', title: 'Terminal 1')];
  }
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        terminalClientProvider('host').overrideWith((ref) async => client),
        workspaceClientProvider('host').overrideWith((ref) async => client),
      ],
      child: const MaterialApp(
        home: WorkspaceTabsScreen(
          hostId: 'host',
          workspace: WorkspaceSummary(
            id: 'workspace-1',
            projectId: 'project',
            name: 'Workspace',
            path: '/repo',
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  test('journal commits before permitting launch and preserves uncertain write/delete', () async {
    const scope = ('host', 'workspace');
    final request = MobilePendingAgentOpen(
      _installed,
      'mobile-tab-agent-0123456789abcdef0123456789abcdef',
    );
    final storage = _ControlledJournal()..writeGate = Completer<void>();
    final registry = MobilePendingAgentOpens(storage: storage);
    var permitted = false;
    final begin = registry.begin(scope, request, retry: false).then((value) {
      permitted = value;
      return value;
    });
    await Future<void>.delayed(Duration.zero);
    expect(permitted, isFalse);
    expect(request.running, isFalse);
    storage.writeGate!.complete();
    expect(await begin, isTrue);
    expect(storage.record?.mutationId, request.mutationId);
    storage.failRemove = true;
    await expectLater(
      registry.finish(scope, request, confirmed: true),
      throwsStateError,
    );
    expect(registry.pending(scope), same(request));
    expect(request.running, isFalse);
    storage.failRemove = false;
    await registry.discard(scope, request);

    storage.failWrite = true;
    await expectLater(
      registry.begin(scope, request, retry: false),
      throwsStateError,
    );
    expect(request.running, isFalse);
    final restored = await registry.restore(scope);
    expect(restored?.mutationId, request.mutationId);
    expect(restored?.restored, isTrue);
    expect(await registry.begin(scope, request, retry: false), isFalse);
  });

  test(
    'secure journal persists exact request and fails closed on malformed data',
    () async {
      const scope = ('host-a', 'workspace-1');
      const other = ('host-b', 'workspace-1');
      final request = MobilePendingAgentOpen(
        _installed,
        'mobile-tab-agent-0123456789abcdef0123456789abcdef',
      );
      final storage = LocalPendingAgentOpenStorage();
      final first = MobilePendingAgentOpens(storage: storage);
      expect(await first.begin(scope, request, retry: false), isTrue);
      // A newly created registry represents a fresh application process. The
      // original process's in-memory running state cannot be trusted.
      final second = MobilePendingAgentOpens(
        storage: LocalPendingAgentOpenStorage(),
      );
      final restored = await second.restore(scope);
      expect(restored, isNotNull);
      expect(restored!.mutationId, request.mutationId);
      expect(restored.choice.id, request.choice.id);
      expect(restored.restored, isTrue);
      expect(restored.running, isFalse);
      expect(await second.restore(other), isNull);
      expect(await second.begin(scope, request, retry: false), isFalse);
      expect(await second.begin(scope, restored, retry: true), isTrue);
      await second.finish(scope, restored, confirmed: true);
      expect(
        await MobilePendingAgentOpens(storage: storage).restore(scope),
        isNull,
      );
      expect(
        () => MobilePendingAgentOpen.fromJson({
          'version': 1,
          'mutationId': 'invalid',
        }),
        throwsFormatException,
      );
    },
  );

  testWidgets(
    'fresh app recovers exact Agent tab through receipt without resending launch',
    (tester) async {
      final client = _AgentClient()
        ..loseResponse = true
        ..supportsAgentTerminalReceipts = true;
      await _mount(tester, client);
      await tester.tap(find.byTooltip('New Tab'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('new-tab-agent-installed-claude')),
      );
      await tester.pumpAndSettle();
      expect(client.opens, hasLength(1));
      final mutation = client.opens.single.$3;
      expect(
        (await LocalPendingAgentOpenStorage().read(('host', 'workspace-1')))
            ?.mutationId,
        mutation,
      );
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      await _mount(tester, client, restarting: true);
      await tester.tap(find.byTooltip('New Tab'));
      await tester.pumpAndSettle();
      expect(find.text('Open existing Agent tab'), findsOneWidget);
      expect(find.text('Retry Agent open'), findsNothing);
      expect(client.receiptReads, 1);
      await tester.tap(find.text('Open existing Agent tab'));
      await tester.pumpAndSettle();
      expect(client.receiptReads, 2);
      expect(client.opens, hasLength(1));
      expect(client.tabs, hasLength(2));
      expect(
        tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
        'agent-1',
      );
      expect(
        await LocalPendingAgentOpenStorage().read(('host', 'workspace-1')),
        isNull,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('unknown restored receipt cannot silently launch another Agent', (
    tester,
  ) async {
    final client = _AgentClient()
      ..loseResponse = true
      ..supportsAgentTerminalReceipts = true;
    await _mount(tester, client);
    await tester.tap(find.byTooltip('New Tab'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('new-tab-agent-installed-claude')),
    );
    await tester.pumpAndSettle();
    await tester.pumpWidget(const SizedBox());
    await tester.pumpAndSettle();
    client.receiptMissing = true;
    await _mount(tester, client, restarting: true);
    await tester.tap(find.byTooltip('New Tab'));
    await tester.pumpAndSettle();
    expect(find.text('No confirmed Agent tab found'), findsOneWidget);
    expect(client.opens, hasLength(1));
    await tester.tap(find.text('Retry Agent open'));
    await tester.pumpAndSettle();
    expect(find.text('Retry unconfirmed Agent open?'), findsOneWidget);
    expect(client.opens, hasLength(1));
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(client.opens, hasLength(1));
    expect(client.tabs, hasLength(2));
    expect(
      await LocalPendingAgentOpenStorage().read(('host', 'workspace-1')),
      isNotNull,
    );
  });

  test(
    'pending opens are isolated by host and workspace and single-flight',
    () async {
      final registry = MobilePendingAgentOpens();
      const a = ('host-a', 'shared-workspace');
      const b = ('host-b', 'shared-workspace');
      const c = ('host-a', 'other-workspace');
      final pending = MobilePendingAgentOpen(_installed, 'mutation-1');
      final another = MobilePendingAgentOpen(_profile, 'mutation-2');
      expect(await registry.begin(a, pending, retry: false), isTrue);
      expect(registry.pending(b), isNull);
      expect(registry.pending(c), isNull);
      expect(await registry.begin(a, another, retry: false), isFalse);
      expect(await registry.begin(a, pending, retry: true), isFalse);
      expect(await registry.discard(a, pending), isFalse);
      expect(await registry.begin(b, another, retry: false), isTrue);
      await registry.finish(a, pending, confirmed: false);
      expect(registry.pending(a), same(pending));
      expect(pending.running, isFalse);
      expect(await registry.begin(a, pending, retry: true), isTrue);
      await registry.finish(a, pending, confirmed: true);
      expect(registry.pending(a), isNull);
      expect(registry.pending(b), same(another));
      await registry.finish(b, another, confirmed: false);
      expect(await registry.discard(b, another), isTrue);
      expect(await registry.begin(b, another, retry: true), isFalse);
    },
  );

  testWidgets(
    'successful catalog can refresh and filter profiles without reopening',
    (tester) async {
      final client = _AgentClient();
      await _mount(tester, client);
      await tester.tap(find.byTooltip('New Tab'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Search Agents'));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('new-tab-agent-search')),
        'CODEX',
      );
      await tester.pumpAndSettle();
      expect(find.text('Review Profile'), findsOneWidget);
      expect(find.text('Claude Code'), findsNothing);
      expect(find.text('New Terminal'), findsOneWidget);

      client.delayedCatalog = Completer<MobileAgentTerminalCatalog>();
      await tester.tap(find.byTooltip('Refresh Agent list'));
      await tester.pump();
      expect(find.text('Checking Host Agents…'), findsOneWidget);
      expect(find.text('Review Profile'), findsNothing);
      expect(client.catalogReads, 2);
      const replacement = MobileAgentTerminalChoice(
        id: 'replacement',
        name: 'New Review Profile',
        agentType: 'codex',
        kind: MobileAgentTerminalKind.profile,
      );
      client.delayedCatalog!.complete(
        const MobileAgentTerminalCatalog(profiles: [replacement]),
      );
      await tester.pumpAndSettle();
      expect(find.text('Review Profile'), findsNothing);
      expect(find.text('New Review Profile'), findsOneWidget);
      await tester.enterText(
        find.byKey(const ValueKey('new-tab-agent-search')),
        'missing',
      );
      await tester.pumpAndSettle();
      expect(find.text('No matching Agents or Profiles'), findsOneWidget);
      await tester.tap(find.byTooltip('Close Agent search'));
      await tester.pumpAndSettle();
      expect(find.text('New Review Profile'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'uncertain launch survives leaving a workspace and is not shared across hosts',
    (tester) async {
      final a = _AgentClient()..loseResponse = true;
      final b = _AgentClient()
        ..catalog = const MobileAgentTerminalCatalog(profiles: [_profile]);
      for (final client in [a, b]) {
        client.tabs = [fakeTab(id: 'first', title: 'Terminal 1')];
        addTearDown(client.dispose);
      }
      tester.view.physicalSize = const Size(320, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final visibleHost = ValueNotifier<String?>('host-a');
      addTearDown(visibleHost.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            terminalClientProvider('host-a').overrideWith((ref) async => a),
            workspaceClientProvider('host-a').overrideWith((ref) async => a),
            terminalClientProvider('host-b').overrideWith((ref) async => b),
            workspaceClientProvider('host-b').overrideWith((ref) async => b),
          ],
          child: MaterialApp(
            home: ValueListenableBuilder<String?>(
              valueListenable: visibleHost,
              builder: (context, hostId, child) => hostId == null
                  ? const Scaffold(body: Text('Host list'))
                  : WorkspaceTabsScreen(
                      hostId: hostId,
                      workspace: const WorkspaceSummary(
                        id: 'workspace-1',
                        projectId: 'project',
                        name: 'Workspace',
                        path: '/repo',
                      ),
                    ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('New Tab'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('new-tab-agent-installed-claude')),
      );
      await tester.pumpAndSettle();
      expect(a.opens, hasLength(1));
      final original = a.opens.single.$3;
      visibleHost.value = null;
      await tester.pumpAndSettle();
      visibleHost.value = 'host-b';
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('New Tab'));
      await tester.pumpAndSettle();
      expect(find.text('Pending Agent: Claude Code'), findsNothing);
      expect(find.text('Review Profile'), findsOneWidget);
      // Change the scope while a chooser is still visible. The old Host row
      // must not send a mutation to the new Host or alter its selected tab.
      visibleHost.value = 'host-a';
      await tester.pumpAndSettle();
      await tester.tap(find.text('Review Profile'));
      await tester.pumpAndSettle();
      expect(b.opens, isEmpty);
      expect(a.opens, hasLength(1));
      await tester.tap(find.byTooltip('New Tab'));
      await tester.pumpAndSettle();
      expect(find.text('Pending Agent: Claude Code'), findsOneWidget);
      await tester.tap(find.text('Retry Agent open'));
      await tester.pumpAndSettle();
      expect(a.opens, hasLength(2));
      expect(a.opens.last.$3, original);
      expect(a.tabs, hasLength(2));
      expect(
        tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
        'agent-1',
      );
      // A late success from the previous Host must not select its tab on B.
      a.delayedOpen = Completer<void>();
      await tester.tap(find.byTooltip('New Tab'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('new-tab-agent-installed-claude')),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      await tester.pump();
      expect(a.opens, hasLength(3));
      visibleHost.value = 'host-b';
      await tester.pumpAndSettle();
      expect(
        tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
        'first',
      );
      a.delayedOpen!.complete();
      await tester.pumpAndSettle();
      expect(b.opens, isEmpty);
      expect(
        tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
        'first',
      );
      visibleHost.value = 'host-a';
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('New Tab'));
      await tester.pumpAndSettle();
      expect(find.text('New Terminal'), findsOneWidget);
      expect(find.text('Pending Agent: Claude Code'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'mismatched Profile acknowledgement is not selected as a success',
    (tester) async {
      final client = _AgentClient()..returnedAgentType = 'claude';
      await _mount(tester, client);
      await tester.tap(find.byTooltip('New Tab'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Review Profile'));
      await tester.pumpAndSettle();
      expect(client.opens, hasLength(1));
      expect(
        tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
        'first',
      );
      await tester.tap(find.byTooltip('New Tab'));
      await tester.pumpAndSettle();
      expect(find.text('Pending Agent: Review Profile'), findsOneWidget);
      client.returnedAgentType = null;
      await tester.tap(find.text('Retry Agent open'));
      await tester.pumpAndSettle();
      expect(client.opens.last.$3, client.opens.first.$3);
      expect(client.tabs, hasLength(2));
      expect(
        tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
        'agent-1',
      );
    },
  );

  testWidgets('New Tab dynamically lists installed Agents and saved profiles', (
    tester,
  ) async {
    final client = _AgentClient();
    await _mount(tester, client);
    expect(client.catalogReads, 0);
    await tester.tap(find.byTooltip('New Tab'));
    await tester.pumpAndSettle();
    expect(find.text('New Terminal'), findsOneWidget);
    expect(find.text('Installed Agents'), findsOneWidget);
    expect(find.text('Claude Code'), findsOneWidget);
    expect(find.text('Saved Agent Profiles'), findsOneWidget);
    expect(find.text('Review Profile'), findsOneWidget);
    expect(
      find.byKey(const ValueKey('new-tab-agent-installed-codex')),
      findsNothing,
    );
    await tester.tap(
      find.byKey(const ValueKey('new-tab-agent-installed-claude')),
    );
    await tester.pumpAndSettle();
    expect(client.opens.single.$1, 'workspace-1');
    expect(client.opens.single.$2, same(_installed));
    expect(client.opens.single.$3, startsWith('mobile-tab-agent-'));
    expect(
      tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
      'agent-1',
    );

    // Reopen: get the current Host inventory, not a stale hard-coded list.
    client.catalog = const MobileAgentTerminalCatalog(profiles: [_profile]);
    await tester.tap(find.byTooltip('New Tab'));
    await tester.pumpAndSettle();
    expect(client.catalogReads, 2);
    expect(find.text('No Agent CLIs detected on this Host'), findsOneWidget);
    expect(
      find.byKey(const ValueKey('new-tab-agent-installed-claude')),
      findsNothing,
    );
    await tester.tap(
      find.byKey(const ValueKey('new-tab-agent-profile-custom-profile')),
    );
    await tester.pumpAndSettle();
    expect(client.opens.last.$2, same(_profile));
    expect(client.opens.last.$3, isNot(client.opens.first.$3));
    expect(
      tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
      'agent-2',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'lost Agent response retries the same identity without duplicate tabs',
    (tester) async {
      final client = _AgentClient()..loseResponse = true;
      await _mount(tester, client);
      await tester.tap(find.byTooltip('New Tab'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('new-tab-agent-installed-claude')),
      );
      await tester.pumpAndSettle();
      expect(client.opens, hasLength(1));
      expect(client.tabs, hasLength(2));
      await tester.tap(find.byTooltip('New Tab'));
      await tester.pumpAndSettle();
      expect(find.text('Pending Agent: Claude Code'), findsOneWidget);
      expect(find.text('New Terminal'), findsNothing);
      await tester.tap(find.text('Retry Agent open'));
      await tester.pumpAndSettle();
      expect(client.opens, hasLength(2));
      expect(client.opens.last.$3, client.opens.first.$3);
      expect(client.tabs, hasLength(2));
      expect(
        tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
        'agent-1',
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('catalog errors retain regular Terminal and can refresh', (
    tester,
  ) async {
    final client = _AgentClient()..errors = 1;
    await _mount(tester, client);
    await tester.tap(find.byTooltip('New Tab'));
    await tester.pumpAndSettle();
    expect(find.text('Could not load Host Agents'), findsOneWidget);
    expect(find.text('New Terminal'), findsOneWidget);
    await tester.tap(find.byTooltip('Refresh Agent list'));
    await tester.pumpAndSettle();
    expect(find.text('Claude Code'), findsOneWidget);
    expect(client.catalogReads, 2);
    await tester.tap(find.text('New Terminal'));
    await tester.pumpAndSettle();
    expect(client.opens, isEmpty);
    expect(
      tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
      'created-1',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('regular Terminal creation is available while discovery runs', (
    tester,
  ) async {
    final client = _AgentClient()
      ..delayedCatalog = Completer<MobileAgentTerminalCatalog>();
    await _mount(tester, client);
    await tester.tap(find.byTooltip('New Tab'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 350));
    expect(find.text('Checking Host Agents…'), findsOneWidget);
    await tester.tap(find.text('New Terminal'));
    await tester.pumpAndSettle();
    client.delayedCatalog!.complete(_catalog);
    await tester.pumpAndSettle();
    expect(client.opens, isEmpty);
    expect(
      tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
      'created-1',
    );
    expect(tester.takeException(), isNull);
  });

  for (final advertised in [false, true]) {
    test('Agent tab wire contract and capability ($advertised)', () async {
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final sockets = <WebSocket>[];
      final requests = <Map<String, Object?>>[];
      addTearDown(() async {
        for (final socket in sockets) {
          await socket.close();
        }
        await server.close(force: true);
      });
      server.listen((request) async {
        final socket = await WebSocketTransformer.upgrade(request);
        sockets.add(socket);
        socket.listen((raw) {
          final message = jsonDecode(raw as String) as Map<String, Object?>;
          final type = message['type'];
          if (type != 'mobile.hello' &&
              type != 'mobile.agentTerminal.catalog' &&
              type != 'mobile.agentTerminal.open' &&
              type != 'mobile.agentTerminal.receipt') {
            return;
          }
          if (socket.readyState != WebSocket.open) return;
          requests.add(message);
          final input = message['payload'] as Map;
          final response = <String, Object?>{
            if (type == 'mobile.hello')
              'runtimeCapabilities': [
                if (advertised) ...[
                  mobileAgentTerminalCapability,
                  mobileAgentTerminalReceiptCapability,
                ],
              ]
            else if (type == 'mobile.agentTerminal.catalog') ...{
              'installed': [
                {'id': 'claude', 'name': 'Claude Code'},
              ],
              'profiles': [
                {
                  'id': 'custom-profile',
                  'name': 'Review Profile',
                  'agentType': 'codex',
                },
              ],
            } else if (type == 'mobile.agentTerminal.receipt') ...{
              if (input['clientMutationId'] == 'missing')
                'status': 'unknown'
              else ...{
                'status': 'found',
                'tabId': 'agent-tab',
                'agentType': input['agentId'] ?? 'codex',
              },
            } else ...{
              'tabId': 'agent-tab',
              'agentType': input['agentId'] ?? 'codex',
            },
          };
          socket.add(
            jsonEncode({'id': message['id'], 'ok': true, 'payload': response}),
          );
        });
      });
      final client = await MobileRuntimeClient.connect(
        'ws://${server.address.address}:${server.port}',
      );
      addTearDown(client.dispose);
      await client.authenticate(deviceId: 'phone', deviceToken: 'token');
      expect(client.supportsAgentTerminals, advertised);
      expect(client.supportsAgentTerminalReceipts, advertised);
      Future<AgentProfileLaunchResult?> receipt(
        MobileAgentTerminalChoice choice, {
        String mutation = 'stable-id',
      }) => client.findAgentTerminalReceipt(
        workspaceId: 'ws',
        choice: choice,
        clientMutationId: mutation,
      );
      Future<AgentProfileLaunchResult> open(MobileAgentTerminalChoice choice) =>
          client.openAgentTerminal(
            workspaceId: 'ws',
            choice: choice,
            clientMutationId: 'stable-id',
          );
      if (!advertised) {
        final count = requests.length;
        await expectLater(
          client.listAgentTerminalChoices(),
          throwsUnsupportedError,
        );
        await expectLater(open(_installed), throwsUnsupportedError);
        await expectLater(receipt(_installed), throwsUnsupportedError);
        expect(requests.length, count);
        return;
      }
      final catalog = await client.listAgentTerminalChoices();
      expect(catalog.installed.single.id, 'claude');
      expect(catalog.profiles.single.id, 'custom-profile');
      expect((await open(catalog.installed.single)).tabId, 'agent-tab');
      expect(requests.last['type'], 'mobile.agentTerminal.open');
      expect(requests.last['payload'], {
        'workspaceId': 'ws',
        'agentId': 'claude',
        'clientMutationId': 'stable-id',
      });
      expect((await open(catalog.profiles.single)).agentType, 'codex');
      expect(requests.last['payload'], {
        'workspaceId': 'ws',
        'profileId': 'custom-profile',
        'clientMutationId': 'stable-id',
      });
      final mutations = requests
          .where((request) => request['type'] == 'mobile.agentTerminal.open')
          .length;
      expect((await receipt(catalog.installed.single))?.tabId, 'agent-tab');
      expect(requests.last['type'], 'mobile.agentTerminal.receipt');
      expect(requests.last['payload'], {
        'workspaceId': 'ws',
        'agentId': 'claude',
        'clientMutationId': 'stable-id',
      });
      expect((await receipt(catalog.profiles.single))?.agentType, 'codex');
      expect(requests.last['payload'], {
        'workspaceId': 'ws',
        'profileId': 'custom-profile',
        'clientMutationId': 'stable-id',
      });
      expect(
        await receipt(catalog.installed.single, mutation: 'missing'),
        isNull,
      );
      expect(
        requests
            .where((request) => request['type'] == 'mobile.agentTerminal.open')
            .length,
        mutations,
      );
    });
  }
}
