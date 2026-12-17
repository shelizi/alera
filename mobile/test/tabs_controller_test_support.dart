part of 'tabs_controller_test.dart';

const _viewOwnerCollision =
    'Terminal view lease is already registered on another Host client';

WorkspaceTabSummary _movedTab() => const WorkspaceTabSummary(
  id: 'tab-1',
  workspaceId: 'workspace-1',
  kind: 'terminal',
  title: 'Moved terminal',
  payload: {
    'terminalSessionId': 'session-tab-1',
    'lastTerminalTabTransfer': {
      'id': 'move-1',
      'from': 'workspace-source',
      'to': 'workspace-1',
      'ptyInstanceToken': 'fixture-original-pty',
    },
  },
);

class _NamedViewClient extends FakeTerminalClient
    implements
        MobileScopedTerminalViewLeaseClient,
        MobileObservedViewLeaseTabRemoval {
  final attachLeases = <String>[];
  final detachLeases = <String>[];
  final attachFailures = <Object>[];
  final removals = <({String tabId, String lease})>[];
  Future<void>? detachCompletion;

  @override
  bool get supportsNamedTerminalViewLease => true;

  @override
  Future<MobileTerminalSession> attachTerminalWithViewLease(
    String tabId, {
    required String viewLeaseId,
    int? cols,
    int? rows,
  }) async {
    attachLeases.add(viewLeaseId);
    if (attachFailures.isNotEmpty) throw attachFailures.removeAt(0);
    return attachTerminal(tabId, cols: cols, rows: rows);
  }

  @override
  Future<void> detachTerminalWithViewLease(
    String sessionId, {
    required String viewLeaseId,
  }) async {
    detachLeases.add(viewLeaseId);
    await detachCompletion;
  }

  @override
  Future<MobileTerminalSession> restartTerminalWithViewLease(
    String tabId, {
    required String viewLeaseId,
    String? sessionId,
    required int cols,
    required int rows,
  }) => throw StateError('Named-view recovery must not restart the terminal');

  @override
  Future<void> removeObservedTabWithViewLease(
    WorkspaceTabSummary tab,
    String expectedViewLeaseId,
  ) async {
    removals.add((tabId: tab.id, lease: expectedViewLeaseId));
    tabs = [
      for (final item in tabs)
        if (item.id != tab.id) item,
    ];
  }
}

ProviderContainer _container(FakeTerminalClient client) {
  final container = ProviderContainer(
    overrides: [
      terminalClientProvider('host-1').overrideWith((ref) async => client),
      workspaceClientProvider('host-1').overrideWith((ref) async => client),
    ],
  );
  addTearDown(container.dispose);
  addTearDown(client.dispose);
  final subscription = container.listen(
    tabsControllerProvider('host-1', 'workspace-1'),
    (_, _) {},
  );
  addTearDown(subscription.close);
  return container;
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
