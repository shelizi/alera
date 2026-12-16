import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_checkout.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_checkout_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_history_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

const _head = '1111111111111111111111111111111111111111';
const _old = '2222222222222222222222222222222222222222';

Map<String, Object?> _wire({
  bool detached = false,
  bool clean = true,
  bool retained = true,
  bool available = true,
}) => {
  'workspaceId': 'ws',
  'projectId': 'p',
  'instanceId': 'instance',
  'registeredBranch': 'main',
  'registeredOid': _head,
  'headOid': detached ? _old : _head,
  'detached': detached,
  'clean': clean,
  'retained': retained,
  'branchAvailable': available,
};

class _Client implements MobileRuntimeClient {
  Map<String, Object?> state = _wire();
  final requests = <Map<String, Object?>>[];
  bool fail = false;
  @override
  bool get supportsWorkspaceGitHistory => true;
  @override
  bool get supportsWorkspaceGitBranchHistory => false;
  @override
  bool get supportsWorkspaceGitHistoryPaging => false;
  @override
  bool get supportsWorkspaceGitIntegrate => false;
  @override
  bool get supportsWorkspaceGitCompare => false;

  @override
  Future<MobileWorkspaceGitHistory> loadWorkspaceGitHistory(
    String workspaceId, {
    int limit = 40,
  }) async {
    return MobileWorkspaceGitHistory(
      branch: state['detached'] == true ? 'HEAD' : 'main',
      checkoutSupported: true,
      detachedHead: state['detached'] == true,
      commits: const [
        MobileWorkspaceGitCommit(
          id: _old,
          summary: 'Older commit',
          message: 'Older commit',
          author: 'Author',
          timestamp: 10,
          parents: [],
        ),
      ],
    );
  }

  @override
  Future<MobileGitCheckoutState> loadWorkspaceGitCheckoutState(
    String workspaceId,
  ) async {
    expect(workspaceId, 'ws');
    return MobileGitCheckoutState.fromJson(state);
  }

  @override
  Future<MobileGitCheckoutState> applyWorkspaceGitCheckout(
    MobileGitCheckoutState observed,
    MobileGitCheckoutAction action,
    String oid, {
    String? newBranch,
  }) async {
    requests.add(observed.request(action, oid, newBranch: newBranch));
    if (fail) throw StateError('Changed');
    final next = action == MobileGitCheckoutAction.save
        ? {...state, 'retained': true}
        : _wire(detached: action == MobileGitCheckoutAction.detach);
    final receipt = observed.verifyReceipt(
      {
        'action': action.name,
        'observed': state,
        'state': next,
        'newBranch': ?newBranch,
      },
      action,
      oid,
      newBranch: newBranch,
    );
    state = next;
    return receipt;
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Connection extends HostConnectionController {
  _Connection(this.client);
  final MobileRuntimeClient client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

Future<void> _mount(WidgetTester tester, _Client client, Widget screen) async {
  tester.view.physicalSize = const Size(320, 640);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider('host')
            .overrideWith(() => _Connection(client)),
      ],
      child: MaterialApp(
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: const TextScaler.linear(1.25)),
          child: child!,
        ),
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () =>
                  Navigator.of(context)
                      .push(MaterialPageRoute(builder: (_) => screen)),
              child: const Text('Open'),
            ),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text('Open'));
  await tester.pumpAndSettle();
}

Future<void> _tap(WidgetTester tester, Finder finder) async {
  final lists = find.byType(ListView);
  if (lists.evaluate().isNotEmpty && finder.evaluate().isEmpty) {
    final list = lists.last;
    await tester.scrollUntilVisible(
      finder,
      180,
      scrollable: find
          .descendant(of: list, matching: find.byType(Scrollable))
          .first,
    );
  } else {
    await tester.ensureVisible(finder);
  }
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets(
    'history checkout and return preserve registered branch on narrow phone',
    (tester) async {
      final client = _Client();
      await _mount(
        tester,
        client,
        const WorkspaceGitHistoryScreen(
          hostId: 'host',
          workspaceId: 'ws',
          workspaceName: 'Workspace',
        ),
      );
      await _tap(tester, find.byTooltip('Git commit actions'));
      await _tap(tester, find.text('Checkout commit (Detached HEAD)'));
      expect(find.text('Registered branch: main'), findsOneWidget);
      expect(client.requests, isEmpty);
      await _tap(
        tester,
        find.widgetWithText(FilledButton, 'Checkout commit (Detached HEAD)'),
      );
      expect(client.requests.single['targetOid'], _old);
      expect(find.text('Detached HEAD'), findsOneWidget);
      await _tap(tester, find.text('Restore'));
      await _tap(tester, find.widgetWithText(FilledButton, 'Return to main'));
      expect(client.requests.last['action'], 'restore');
      expect(client.requests.last['targetOid'], _head);
      expect(find.text('Detached HEAD'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('unsaved detached commit can be saved before returning', (
    tester,
  ) async {
    final client = _Client()..state = _wire(detached: true, retained: false);
    await _mount(
      tester,
      client,
      const WorkspaceGitCheckoutScreen(hostId: 'host', workspaceId: 'ws'),
    );
    final restore = find.widgetWithText(FilledButton, 'Return to main');
    await tester.scrollUntilVisible(
      restore,
      120,
      scrollable: find
          .descendant(
            of: find.byType(ListView),
            matching: find.byType(Scrollable),
          )
          .first,
    );
    expect(tester.widget<FilledButton>(restore).onPressed, isNull);
    await tester.scrollUntilVisible(
      find.byType(TextField),
      -120,
      scrollable: find
          .descendant(
            of: find.byType(ListView),
            matching: find.byType(Scrollable),
          )
          .first,
    );
    await tester.enterText(find.byType(TextField), 'feature/rescue');
    await tester.pumpAndSettle();
    await _tap(
      tester,
      find.widgetWithText(FilledButton, 'Save detached commit as branch'),
    );
    expect(client.requests.single['action'], 'save');
    expect(client.requests.single['newBranch'], 'feature/rescue');
    expect(client.requests.single['targetOid'], _old);
    await _tap(tester, restore);
    expect(client.requests.last['action'], 'restore');
    expect(tester.takeException(), isNull);
  });

  testWidgets('dirty checkout is disabled and stale apply requires refresh', (
    tester,
  ) async {
    final client = _Client()..state = _wire(clean: false);
    await _mount(
      tester,
      client,
      const WorkspaceGitCheckoutScreen(
        hostId: 'host',
        workspaceId: 'ws',
        targetOid: _old,
      ),
    );
    final button = find.widgetWithText(
      FilledButton,
      'Checkout commit (Detached HEAD)',
    );
    await tester.scrollUntilVisible(
      button,
      150,
      scrollable: find
          .descendant(
            of: find.byType(ListView),
            matching: find.byType(Scrollable),
          )
          .first,
    );
    expect(tester.widget<FilledButton>(button).onPressed, isNull);
    expect(client.requests, isEmpty);
    client.state = _wire();
    await _tap(tester, find.byTooltip('Refresh checkout'));
    client.fail = true;
    await _tap(tester, button);
    expect(
      find.text(
        'Checkout operation not confirmed. Refresh before trying again.',
      ),
      findsOneWidget,
    );
    expect(find.text('Refresh checkout state'), findsOneWidget);
    expect(client.requests, hasLength(1));
    expect(tester.takeException(), isNull);
  });

  test('checkout receipt requires exact identity and registered branch', () {
    final observed = MobileGitCheckoutState.fromJson(_wire());
    expect(
      () => MobileGitCheckoutState.fromJson({..._wire(), 'headOid': _old}),
      throwsFormatException,
    );
    expect(
      () => observed.verifyReceipt(
        {
          'action': 'detach',
          'observed': observed.wire,
          'state': {..._wire(detached: true), 'instanceId': 'new'},
        },
        MobileGitCheckoutAction.detach,
        _old,
      ),
      throwsStateError,
    );
    final detached = MobileGitCheckoutState.fromJson(
      _wire(detached: true, retained: false),
    );
    expect(
      () => detached.request(MobileGitCheckoutAction.restore, _head),
      throwsStateError,
    );
  });
}
