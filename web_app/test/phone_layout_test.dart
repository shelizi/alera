import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementAgentPanel;
import 'package:alera_mobile/management_client.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_language.dart';
import 'package:alera_web/src/app/theme/alera_web_theme.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/account/application/web_account_session.dart';
import 'package:alera_web/src/features/automations/presentation/automations_page.dart';
import 'package:alera_web/src/features/management/application/file_saver.dart';
import 'package:alera_web/src/features/management/application/open_chats.dart';
import 'package:alera_web/src/features/quotas/application/agent_quotas.dart';
import 'package:alera_web/src/features/quotas/presentation/quotas_page.dart';
import 'package:alera_web/src/features/workbench/application/agent_alerts.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/link_opener.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/domain/agent_alert.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera_web/src/features/workbench/presentation/agents_page.dart';
import 'package:alera_web/src/features/workbench/presentation/archived_workspaces_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/host_details_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/phone_workbench.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_page.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_side_panel.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_riverpod/misc.dart';
import 'package:flutter_test/flutter_test.dart';

import 'sidebar_fixture.dart';

class _Client extends FixtureClient {
  _Client(super.snapshot, {required this.chats});

  /// Whether the Host has the group chat.
  final bool chats;

  /// What is in the group chat.
  static const messages = [
    {
      'sequence': 1,
      'id': 'm1',
      'projectId': '',
      'author': 'bot',
      'authorName': 'Scout',
      'kind': 'text',
      'text': 'See main.dart:12 and old.dart',
      'createdAt': '2026-12-31T08:00:00Z',
      'fileLinks': [
        {
          'text': 'main.dart:12',
          'line': 12,
          'near': true,
          'files': [
            {
              'name': 'main.dart',
              'ref': 'one',
              'shown': 'lib/main.dart',
              'worktree': 'main',
              'workspaceId': 'main',
            },
          ],
        },
        {
          'text': 'old.dart',
          'near': true,
          'files': [
            {
              'name': 'old.dart',
              'ref': 'two',
              'shown': 'lib/old.dart',
              'worktree': 'gone',
              'workspaceId': 'gone',
            },
          ],
        },
      ],
    },
  ];

  @override
  bool supportsWorkspaceArchive = true;
  @override
  bool get isConnectionUsable => true;
  @override
  bool get supportsAgentHistory => true;
  @override
  Set<String> get runtimeCapabilities => chats
      ? const {mobileManagementCapability, mobileRoomsCapability}
      : const {};
  @override
  Future<List<WorkspaceTabSummary>> listTabs(String workspaceId) async =>
      const [];
  @override
  Future<Object?> request(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async => switch (type.replaceFirst('mobile.management.', '')) {
    'access' => {
      'enabled': true,
      'mode': 'control',
      'canControl': true,
      'canReview': false,
      'providers': ['codex'],
      'defaultProvider': 'codex',
      'mcpEnabled': true,
    },
    'rooms' => {
      'rooms': <Object?>[],
      'room': {'unread': 0, 'features': <Object?>[]},
    },
    'roomAgents' => {'agents': <Object?>[]},
    'roomMessages' => {
      'messages': messages,
      'assignments': <Object?>[],
      'hasMore': false,
    },
    _ => {'items': <Object?>[], 'hasMore': false},
  };

  /// Everything else is something this Host is too old for.
  @override
  Object? noSuchMethod(Invocation invocation) =>
      invocation.isGetter && '${invocation.memberName}'.contains('"supports')
      ? false
      : super.noSuchMethod(invocation);
}

/// An account that records which devices it is asked to change.
class _Account implements WebAccountSession {
  final changes = <String>[];
  String hostName = 'Studio PC';

  /// Why the server changes nothing.
  String? refusal;

  @override
  Future<void> changeDevice(
    CloudDevice device,
    CloudDeviceAction action, {
    String value = '',
  }) async {
    changes.add('${action.name} ${device.id} $value');
    if (refusal case final reason?) throw StateError(reason);
    hostName = value;
  }

  @override
  Object? noSuchMethod(Invocation invocation) =>
      throw UnimplementedError('${invocation.memberName}');
}

class _SignedIn(final WebAccountSession _session) extends WebAccountController {
  @override
  WebAccountSession? build() => _session;
}

class _AlertPort implements AgentAlertPort {
  @override
  bool isWatched = false;
  @override
  bool isAllowed = false;
  @override
  String? readChoice() => null;
  @override
  void writeChoice(String value) {}
  @override
  Future<bool> requestPermission() async => false;
  @override
  void showCount(int value) {}
  @override
  bool show(AgentAlert alert, {required void Function() onOpen}) => false;
}

class _Transfer extends Fake implements TerminalTransfer {
  @override
  void Function() receive({
    required bool Function() isCurrent,
    required bool Function() acceptsPaste,
    void Function(String text)? onText,
    required void Function(List<LocalFile> files) onFiles,
    void Function(bool over)? onHover,
  }) => () {};
}

const _phone = Size(390, 844);

Future<void> _settle(WidgetTester tester) async {
  for (var i = 0; i < 10; i++) {
    await tester.pump(const Duration(milliseconds: 60));
  }
}

/// Runs [body] with the workbench, and ends its timers.
void _testWorkbench(
  String name,
  Future<void> Function(WidgetTester tester, ProviderContainer container)
  body, {
  Size size = _phone,
  bool opened = true,
  bool chats = true,

  /// Whose devices the server lists. Null when it is too old for that.
  _Account? account,
}) => testWidgets(name, (tester) async {
  tester.view
    ..physicalSize = size
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final host = CloudRuntimeProfile(
    id: fixtureHost,
    name: 'Studio PC',
    lastSeenAt: DateTime.utc(2026, 12, 30),
    relayPublicKey: 'key',
    relayKeyVersion: 1,
  );
  final client = _Client(
    snapshotOf(
      projects: [project('alera')],
      workspaces: [
        workspace('main', main: true),
        workspace('old', archived: true),
        workspace('older', archived: true),
      ],
      agents: [
        for (final (index, type) in const [
          'claude',
          'codex',
          'antigravity',
          'cursor',
          'opencode',
          'copilot',
        ].indexed)
          agent('t$index', 'main', type: type, tool: 'Bash'),
      ],
    ),
    chats: chats,
  );
  final container = ProviderContainer(
    overrides: <Override>[
      ...fixtureOverrides(client),
      webLanguageProvider.overrideWithBuild((_, _) => .english),
      agentAlertPortProvider.overrideWithValue(_AlertPort()),
      linkOpenerProvider.overrideWithValue((_) {}),
      terminalTransferProvider.overrideWithValue(_Transfer()),
      fileSaverProvider.overrideWithValue((_, _) {}),
      onlineHostsProvider.overrideWith((_) async => [host]),
      agentQuotasProvider.overrideWithBuild((_, _) async => null),
      if (account != null)
        webAccountControllerProvider.overrideWith(() => _SignedIn(account)),
      accountDevicesProvider.overrideWith(
        (_) async => [
          if (account != null)
            .new(
              id: fixtureHost,
              isHost: true,
              name: account.hostName,
              approved: true,
              online: true,
              lastIp: '192.0.2.7',
            ),
        ],
      ),
    ],
  );
  await tester.pumpWidget(
    UncontrolledProviderScope(
      container: container,
      child: MaterialApp(
        theme: buildAleraWebTheme(),
        home: WorkbenchPage(initialHost: host),
      ),
    ),
  );
  await _settle(tester);
  if (opened) {
    container.read(workbenchPlaceControllerProvider.notifier)
      ..openHost(fixtureHost)
      ..openWorkspace('main');
    await _settle(tester);
  }
  await body(tester, container);
  await tester.pumpWidget(const SizedBox());
  await tester.pump();
  container.dispose();
});

Finder _page(String label) => find.descendant(
  of: find.byType(PhoneNavigation),
  matching: find.text(label),
);

Finder _inHeader(String label) =>
    find.descendant(of: find.byType(PhoneHeader), matching: find.text(label));

void main() {
  _testWorkbench('the pages along the bottom are those of the phone app', (
    tester,
    container,
  ) async {
    final places = [
      for (final label in ['Chats', 'Workspace', 'Agents', 'Quotas'])
        tester.getCenter(_page(label)).dx,
    ];
    expect(places, [...places]..sort());
    expect(_page('Automations'), findsNothing);

    await tester.tap(_page('Quotas'));
    await _settle(tester);
    expect(find.byType(QuotasPage), findsOneWidget);
    // This Host cannot tell them.
    expect(find.textContaining('Update Alera'), findsWidgets);

    await tester.tap(find.byTooltip('More Actions'));
    await _settle(tester);
    await tester.tap(find.text('Automations'));
    await _settle(tester);
    expect(find.byType(AutomationsPage), findsOneWidget);
  });

  _testWorkbench('files and version control are named outside the chats', (
    tester,
    container,
  ) async {
    final view = currentWorkbenchViewProvider;
    for (final (shown, label, panel) in const [
      (WorkbenchView.workspace, 'Files', WorkbenchPanel.explorer),
      (WorkbenchView.agents, 'Git', WorkbenchPanel.sourceControl),
      (WorkbenchView.quotas, 'Files', WorkbenchPanel.explorer),
      (WorkbenchView.automations, 'Git', WorkbenchPanel.sourceControl),
    ]) {
      container.read(view.notifier).show(shown);
      await _settle(tester);
      expect(_inHeader('Files'), findsOneWidget);
      expect(_inHeader('Git'), findsOneWidget);
      await tester.tap(_inHeader(label));
      await _settle(tester);
      expect(
        tester
            .widget<WorkspaceSidePanel>(find.byType(WorkspaceSidePanel))
            .panel,
        panel,
      );
      // The drawer says which of its icons is shown.
      expect(
        find.descendant(
          of: find.byType(WorkspaceSidePanel),
          matching: find.text(panel.label),
        ),
        findsWidgets,
      );
      expect(container.read(view), shown);
      tester.state<ScaffoldState>(find.byType(Scaffold).first).closeEndDrawer();
      await _settle(tester);
    }
  });

  for (final chats in [true, false]) {
    _testWorkbench(
      'the chats have no files, with a title of their own: $chats',
      (tester, container) async {
        await tester.tap(_page('Chats'));
        await _settle(tester);
        expect(
          container.read(currentWorkbenchViewProvider),
          WorkbenchView.chats,
        );
        expect(find.byType(PhoneHeader), chats ? findsNothing : findsOneWidget);
        expect(find.text('Files'), findsNothing);
        expect(find.text('Git'), findsNothing);

        await tester.tap(_page('Workspace'));
        await _settle(tester);
        expect(_inHeader('Files'), findsOneWidget);
        expect(_inHeader('Git'), findsOneWidget);
      },
      chats: chats,
    );
  }

  _testWorkbench('an archived workspace comes back from the menu', (
    tester,
    container,
  ) async {
    await tester.tap(find.byTooltip('More Actions'));
    await _settle(tester);
    await tester.tap(find.text('Archived Workspaces'));
    await _settle(tester);
    Finder inDialog(String text) => find.descendant(
      of: find.byType(ArchivedWorkspacesDialog),
      matching: find.text(text),
    );
    expect(inDialog('old'), findsOneWidget);
    expect(inDialog('main'), findsNothing);
    await tester.enterText(
      find.descendant(
        of: find.byType(ArchivedWorkspacesDialog),
        matching: find.byType(TextField),
      ),
      'OLDER',
    );
    await _settle(tester);
    expect(inDialog('old'), findsNothing);
    await tester.tap(inDialog('Restore'));
    await _settle(tester);
    expect(find.byType(ArchivedWorkspacesDialog), findsNothing);
    final client = await container.read(
      hostConnectionProvider(fixtureHost).future,
    );
    expect((client as _Client).calls, ['restore older']);
    expect(
      container.read(workbenchPlaceControllerProvider)?.workspaceId,
      'older',
    );
  });

  _testWorkbench('the menu tells about the Host and offers a new name', (
    tester,
    container,
  ) async {
    Future<void> choose(String entry) async {
      await tester.tap(find.byTooltip('More Actions'));
      await _settle(tester);
      await tester.tap(find.text(entry));
      await _settle(tester);
    }

    await choose('Host Details');
    final details = find.byType(HostDetailsDialog);
    for (final text in ['Studio PC', 'Online', '192.0.2.7', fixtureHost]) {
      expect(
        find.descendant(of: details, matching: find.text(text)),
        findsOneWidget,
        reason: text,
      );
    }
    expect(tester.takeException(), isNull);
    await tester.tap(find.text('Close'));
    await _settle(tester);

    await choose('Rename Host');
    expect(
      tester
          .widget<TextField>(
            find.descendant(
              of: find.byType(AlertDialog),
              matching: find.byType(TextField),
            ),
          )
          .controller!
          .text,
      'Studio PC',
    );
    expect(
      find.text('This changes the name shown on all devices of this account.'),
      findsOneWidget,
    );
    await tester.tap(find.text('Cancel'));
    await _settle(tester);
  }, account: _Account());

  for (final refusal in [null, 'The server refused.']) {
    final account = _Account()..refusal = refusal;
    _testWorkbench('a new name of the Host is sent, refused: $refusal', (
      tester,
      container,
    ) async {
      Future<void> choose(String entry) async {
        await tester.tap(find.byTooltip('More Actions'));
        await _settle(tester);
        await tester.tap(find.text(entry));
        await _settle(tester);
      }

      await choose('Rename Host');
      final dialog = find.byType(AlertDialog);
      await tester.enterText(
        find.descendant(of: dialog, matching: find.byType(TextField)),
        'Laptop',
      );
      await tester.tap(
        find.descendant(of: dialog, matching: find.text('Rename')),
      );
      await _settle(tester);
      expect(dialog, findsNothing);
      expect(account.changes, ['rename $fixtureHost Laptop']);
      expect(
        find.text('The server refused.'),
        refusal == null ? findsNothing : findsOneWidget,
      );

      await choose('Host Details');
      expect(
        find.descendant(
          of: find.byType(HostDetailsDialog),
          matching: find.text(refusal == null ? 'Laptop' : 'Studio PC'),
        ),
        findsOneWidget,
      );
    }, account: account);
  }

  _testWorkbench('what the Host or the server cannot do is left out', (
    tester,
    container,
  ) async {
    final client = await container.read(
      hostConnectionProvider(fixtureHost).future,
    );
    (client as _Client).supportsWorkspaceArchive = false;
    await tester.tap(find.byTooltip('More Actions'));
    await _settle(tester);
    expect(find.text('Host Details'), findsOneWidget);
    expect(find.text('Archived Workspaces'), findsNothing);
    expect(find.text('Rename Host'), findsNothing);
  });

  _testWorkbench('back takes one step to the page that led here', (
    tester,
    container,
  ) async {
    WorkbenchView view() => container.read(currentWorkbenchViewProvider);
    Future<void> back() async {
      await tester.binding.handlePopRoute();
      await _settle(tester);
    }

    await tester.tap(_page('Quotas'));
    await _settle(tester);
    await tester.tap(find.byTooltip('More Actions'));
    await _settle(tester);
    await tester.tap(find.text('Automations'));
    await _settle(tester);
    expect(view(), WorkbenchView.automations);

    // A side that is open goes first.
    await tester.tap(_inHeader('Files'));
    await _settle(tester);
    expect(find.byType(WorkspaceSidePanel), findsOneWidget);
    await back();
    expect(find.byType(WorkspaceSidePanel), findsNothing);
    expect(view(), WorkbenchView.automations);

    await back();
    expect(view(), WorkbenchView.quotas);
    final route = ModalRoute.of(tester.element(find.byType(WorkbenchPage)))!;
    expect(route.willHandlePopInternally, isFalse);
  });

  _testWorkbench('a page chosen along the bottom is no step to take back', (
    tester,
    container,
  ) async {
    final route = ModalRoute.of(tester.element(find.byType(WorkbenchPage)))!;
    container.read(currentWorkbenchViewProvider.notifier).show(.agents);
    await _settle(tester);
    expect(route.willHandlePopInternally, isTrue);
    for (final label in ['Quotas', 'Chats', 'Workspace', 'Agents']) {
      await tester.tap(_page(label));
      await _settle(tester);
      expect(route.willHandlePopInternally, isFalse, reason: label);
    }
  });

  _testWorkbench('back puts the keyboard away before anything else', (
    tester,
    container,
  ) async {
    container.read(currentWorkbenchViewProvider.notifier).show(.agents);
    await _settle(tester);
    await tester.tap(
      find.descendant(
        of: find.byType(AgentsPage),
        matching: find.byType(TextField),
      ),
    );
    tester.view.viewInsets = const FakeViewPadding(bottom: 300);
    await _settle(tester);
    await tester.binding.handlePopRoute();
    tester.view.viewInsets = FakeViewPadding.zero;
    await _settle(tester);
    expect(tester.testTextInput.isVisible, isFalse);
    expect(container.read(currentWorkbenchViewProvider), WorkbenchView.agents);
    await tester.binding.handlePopRoute();
    await _settle(tester);
    expect(
      container.read(currentWorkbenchViewProvider),
      WorkbenchView.workspace,
    );
  });

  _testWorkbench('a file a message names opens in the workspace', (
    tester,
    container,
  ) async {
    await tester.tap(_page('Chats'));
    await _settle(tester);
    const input = Key('management-room-input');
    await tester.enterText(find.byKey(input), 'not sent yet');
    final chat = tester.state(find.byType(ManagementAgentPanel));

    await tester.tapOnText(find.textRange.ofSubstring('main.dart:12'));
    await _settle(tester);
    expect(
      container.read(currentWorkbenchViewProvider),
      WorkbenchView.workspace,
    );
    final place = container.read(workbenchPlaceControllerProvider)!;
    expect(place.workspaceId, 'main');
    expect(place.showDocument, isTrue);
    expect((place.document!.path, place.document!.line), ('lib/main.dart', 12));
    expect(container.read(openChatsProvider(fixtureHost)).files, isEmpty);

    await tester.binding.handlePopRoute();
    await _settle(tester);
    expect(container.read(currentWorkbenchViewProvider), WorkbenchView.chats);
    // The very same one, so it is where it was.
    expect(tester.state(find.byType(ManagementAgentPanel)), same(chat));
    expect(
      tester.widget<TextField>(find.byKey(input)).controller!.text,
      'not sent yet',
    );

    // Its workspace is gone, so only the chat can show it.
    await tester.tapOnText(find.textRange.ofSubstring('old.dart'));
    await _settle(tester);
    expect(container.read(currentWorkbenchViewProvider), WorkbenchView.chats);
    expect(
      container.read(openChatsProvider(fixtureHost)).files.single.name,
      'old.dart',
    );
  });

  _testWorkbench('without a workspace there are no files to lead to', (
    tester,
    container,
  ) async {
    expect(find.byType(PhoneHeader), findsOneWidget);
    expect(_inHeader('Files'), findsNothing);
    expect(_inHeader('Git'), findsNothing);
  }, opened: false);

  for (final width in [320.0, 390.0]) {
    _testWorkbench('the tools of the Agents take two rows at $width', (
      tester,
      container,
    ) async {
      await tester.tap(_page('Agents'));
      await _settle(tester);
      final page = tester.getTopLeft(find.byType(AgentsPage)).dy;
      final list = find.descendant(
        of: find.byType(AgentsPage),
        matching: find.byType(ListView),
      );
      expect(tester.getTopLeft(list).dy - page, lessThan(130));
      expect(find.text('Global Agents'), findsNothing);

      // The types are one dropdown beside the other filter.
      final types = find.byKey(
        const ValueKey('web-agent-feed-type-filter-menu'),
      );
      expect(tester.getSize(types).height, greaterThanOrEqualTo(48));
      expect(
        tester.getCenter(find.text('Unread Only')).dy,
        closeTo(tester.getCenter(types).dy, 1),
      );
      await tester.tap(types);
      await _settle(tester);
      expect(
        find.byKey(const ValueKey('web-agent-feed-type-filter-claude')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('web-agent-feed-type-filter-codex')),
        findsOneWidget,
      );
      await tester.tap(types);
      await _settle(tester);
      expect(tester.takeException(), isNull);

      await tester.tap(find.byTooltip('Agent List Actions'));
      await _settle(tester);
      for (final action in [
        'Mark All as Read',
        'Clear Finished',
        'Search History',
      ]) {
        expect(find.text(action), findsOneWidget);
      }
      expect(tester.takeException(), isNull);
    }, size: Size(width, 740));
  }

  _testWorkbench('a wide window keeps the tools of the Agents in sight', (
    tester,
    container,
  ) async {
    container.read(currentWorkbenchViewProvider.notifier).show(.agents);
    await _settle(tester);
    for (final text in [
      'Global Agents',
      'Unread Only',
      'Mark All as Read',
      'Clear Finished',
      'Search History',
    ]) {
      expect(find.text(text), findsOneWidget);
    }
    expect(find.byTooltip('Agent List Actions'), findsNothing);
    expect(find.byType(PhoneNavigation), findsNothing);
    // The way back leaves the Host, as before.
    expect(
      ModalRoute.of(tester.element(find.byType(WorkbenchPage)))!
          .willHandlePopInternally,
      isFalse,
    );
  }, size: const Size(1280, 800));
}
