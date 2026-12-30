import 'dart:io';
import 'dart:ui' as ui;

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_language.dart';
import 'package:alera_web/src/app/theme/alera_web_theme.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/management/presentation/bots_section.dart';
import 'package:alera_web/src/features/quotas/application/agent_quotas.dart';
import 'package:alera_web/src/features/workbench/application/agent_alerts.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/link_opener.dart';
import 'package:alera_web/src/features/workbench/domain/agent_alert.dart';
import 'package:alera_web/src/features/workbench/presentation/host_menu.dart';
import 'package:alera_web/src/features/workbench/presentation/phone_workbench.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_page.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_status_bar.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_sidebar.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_riverpod/misc.dart';
import 'package:flutter_test/flutter_test.dart';

import 'sidebar_fixture.dart';

const _screenshotDir = 'F:/c/bot-live/web-host-switch';

CloudRuntimeProfile _host(String id, String name) => .new(
  id: id,
  name: name,
  lastSeenAt: DateTime.utc(2026, 12, 30),
  relayPublicKey: 'key-$id',
  relayKeyVersion: 1,
);

class _FakeClient extends FixtureClient {
  _FakeClient(super.snapshot);

  @override
  bool get supportsAgentQuotas => false;
  @override
  bool get supportsAgentHistory => false;
  @override
  bool get supportsWorkspaceGitHistory => false;
  @override
  bool get supportsWorkspaceGitBranchManage => false;
  @override
  bool get supportsWorkspaceBranchSwitch => false;
  @override
  bool get supportsWorkspaceContentSearch => false;
  @override
  Future<List<WorkspaceTabSummary>> listTabs(String workspaceId) async =>
      const [];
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

Future<void> _loadFonts() async {
  Future<void> load(String family, String path) async {
    final bytes = await File(path).readAsBytes();
    final loader = FontLoader(family)
      ..addFont(Future.value(ByteData.sublistView(bytes)));
    await loader.load();
  }

  await load('Inter', 'assets/fonts/Inter-Latin.ttf');
  await load(
    'packages/lucide_icons_flutter/Lucide',
    'assets/fonts/Lucide-Used.ttf',
  );
}

Future<void> _capture(
  WidgetTester tester,
  GlobalKey boundaryKey,
  String name,
) async {
  if (!Directory(_screenshotDir).existsSync()) return;
  await tester.runAsync(() async {
    final boundary =
        boundaryKey.currentContext!.findRenderObject()!
            as RenderRepaintBoundary;
    final image = await boundary.toImage(pixelRatio: 1.5);
    final data = await image.toByteData(format: ui.ImageByteFormat.png);
    image.dispose();
    await File('$_screenshotDir/$name')
        .writeAsBytes(data!.buffer.asUint8List());
  });
}

void main() {
  setUpAll(_loadFonts);

  final studio = _host('host-studio', 'Studio PC');
  final laptop = _host('host-laptop', 'Laptop');

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 6; i++) {
      await tester.pump(const Duration(milliseconds: 50));
    }
  }

  Future<(ProviderContainer, GlobalKey, List<String>)> mount(
    WidgetTester tester, {
    required Size size,
    List<ProjectSummary>? projects,
    FakeViewPadding? padding,
    FakeViewPadding? viewPadding,
  }) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    if (padding != null) tester.view.padding = padding;
    if (viewPadding != null) tester.view.viewPadding = viewPadding;
    addTearDown(tester.view.reset);
    final events = <String>[];
    final client = _FakeClient(
      snapshotOf(
        projects:
            projects ?? [project('alera'), project('notes', kind: 'folder')],
        workspaces: [
          workspace('main', main: true),
          workspace('feat-host-switch'),
        ],
        agents: [agent('t1', 'main', tool: 'Bash')],
      ),
    );
    final container = ProviderContainer(
      overrides: <Override>[
        ...fixtureOverrides(client),
        webLanguageProvider.overrideWithBuild((_, _) => .english),
        agentAlertPortProvider.overrideWithValue(_AlertPort()),
        linkOpenerProvider.overrideWithValue((_) {}),
        onlineHostsProvider.overrideWith((_) async => [studio, laptop]),
        agentQuotasProvider.overrideWithBuild((_, _) async => null),
      ],
    );
    addTearDown(container.dispose);
    final key = GlobalKey();
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: RepaintBoundary(
          key: key,
          child: MaterialApp(
            debugShowCheckedModeBanner: false,
            theme: buildAleraWebTheme(),
            home: Builder(
              builder: (context) => Scaffold(
                body: Center(
                  child: TextButton(
                    onPressed: () {
                      events.add('opened');
                      Navigator.of(context).push(
                        MaterialPageRoute<void>(
                          builder: (_) => WorkbenchPage(initialHost: studio),
                        ),
                      );
                    },
                    child: const Text('Hosts Root'),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Hosts Root'));
    await settle(tester);
    return (container, key, events);
  }

  testWidgets('wide desktop switches Host upward from bottom-left status bar', (
    tester,
  ) async {
    final (_, key, _) = await mount(tester, size: const Size(1280, 800));

    // No Host header or empty band sits above BotsSection in WorkspaceSidebar.
    expect(
      find.descendant(
        of: find.byType(WorkspaceSidebar),
        matching: find.byType(HostMenu),
      ),
      findsNothing,
    );
    expect(
      tester.getTopLeft(find.byType(BotsSection)).dy,
      tester.getTopLeft(find.byType(WorkspaceSidebar)).dy,
    );

    final statusBar = find.byType(WorkbenchStatusBar);
    final hostMenu = find.descendant(
      of: statusBar,
      matching: find.byType(HostMenu),
    );
    expect(hostMenu, findsOneWidget);
    expect(find.text('Studio PC'), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('host-menu-trigger')));
    await settle(tester);

    final popup = find.byKey(const ValueKey('host-menu-popup'));
    expect(popup, findsOneWidget);
    expect(
      tester.getBottomLeft(popup).dy,
      lessThanOrEqualTo(tester.getTopLeft(statusBar).dy),
    );
    expect(find.text('Laptop'), findsOneWidget);
    expect(find.text('My Hosts'), findsOneWidget);

    await _capture(tester, key, 'wide.png');

    await tester.tap(find.byKey(const ValueKey('host-menu-item-host-laptop')));
    await settle(tester);
    expect(popup, findsNothing);
    expect(find.text('Laptop'), findsOneWidget);

    // My Hosts returns to the host list route.
    await tester.tap(find.byKey(const ValueKey('host-menu-trigger')));
    await settle(tester);
    await tester.tap(find.byKey(const ValueKey('host-menu-manage')));
    await settle(tester);
    expect(find.text('Hosts Root'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'narrow desktop keeps bottom-left Host switcher and clean drawer',
    (tester) async {
      final (container, key, _) = await mount(
        tester,
        size: const Size(700, 800),
      );

      final statusBar = find.byType(WorkbenchStatusBar);
      expect(
        find.descendant(of: statusBar, matching: find.byType(HostMenu)),
        findsOneWidget,
      );

      final scaffold = tester.state<ScaffoldState>(find.byType(Scaffold).last);
      scaffold.openDrawer();
      await settle(tester);

      expect(
        find.descendant(
          of: find.byType(WorkspaceSidebar),
          matching: find.byType(HostMenu),
        ),
        findsNothing,
      );
      expect(
        tester.getTopLeft(find.byType(BotsSection)).dy,
        tester.getTopLeft(find.byType(WorkspaceSidebar)).dy,
      );

      scaffold.closeDrawer();
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      await settle(tester);

      await tester.tap(find.byKey(const ValueKey('host-menu-trigger')));
      await settle(tester);

      final popup = find.byKey(const ValueKey('host-menu-popup'));
      expect(popup, findsOneWidget);
      expect(
        tester.getBottomLeft(popup).dy,
        lessThanOrEqualTo(tester.getTopLeft(statusBar).dy),
      );

      await _capture(tester, key, 'narrow.png');

      await tester.tap(
        find.byKey(const ValueKey('host-menu-item-host-laptop')),
      );
      await settle(tester);
      expect(find.text('Laptop'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
      await tester.pump();
      container.dispose();
    },
  );

  testWidgets('phone browser switches Host from bottom-left of drawer', (
    tester,
  ) async {
    final (container, key, _) = await mount(tester, size: const Size(390, 844));

    await tester.tap(find.byTooltip('Projects'));
    await settle(tester);

    expect(
      find.descendant(
        of: find.byType(WorkspaceSidebar),
        matching: find.byType(HostMenu),
      ),
      findsNothing,
    );
    expect(
      tester.getTopLeft(find.byType(BotsSection)).dy,
      tester.getTopLeft(find.byType(WorkspaceSidebar)).dy,
    );

    final phoneStatus = find.byType(PhoneStatus);
    expect(
      find.descendant(of: phoneStatus, matching: find.byType(HostMenu)),
      findsOneWidget,
    );

    await tester.tap(find.byKey(const ValueKey('host-menu-trigger')));
    await settle(tester);

    final popup = find.byKey(const ValueKey('host-menu-popup'));
    expect(popup, findsOneWidget);
    expect(
      tester.getBottomLeft(popup).dy,
      lessThanOrEqualTo(tester.getTopLeft(phoneStatus).dy),
    );

    await _capture(tester, key, 'phone.png');

    await tester.tap(find.byKey(const ValueKey('host-menu-item-host-laptop')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    await settle(tester);
    expect(
      find.descendant(
        of: find.byType(PhoneHeader),
        matching: find.text('Laptop'),
      ),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox());
    await tester.pump();
    container.dispose();
  });

  testWidgets('smallest phone drawer does not overflow with active branch', (
    tester,
  ) async {
    final (container, _, _) = await mount(tester, size: const Size(320, 740));
    await tester.tap(find.byTooltip('Projects'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    await settle(tester);
    await tester.tap(find.text('main'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    await settle(tester);
    await tester.tap(find.byTooltip('Projects'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    await settle(tester);
    expect(find.byType(PhoneStatus), findsOneWidget);
    expect(find.byType(HostMenu), findsOneWidget);
    expect(
      container.read(hostConnectionProvider('host-studio')).hasValue,
      true,
    );
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox());
    await tester.pump();
    container.dispose();
  });

  testWidgets(
    'phone drawer keeps single HostMenu fixed above bottom safe area while scrolling',
    (tester) async {
      final manyProjects = [
        project('alera'),
        for (var i = 1; i <= 16; i++)
          project('project-${i.toString().padLeft(2, '0')}', kind: 'folder'),
      ];
      final (container, key, _) = await mount(
        tester,
        size: const Size(390, 844),
        projects: manyProjects,
        padding: const FakeViewPadding(top: 59, bottom: 34),
        viewPadding: const FakeViewPadding(top: 59, bottom: 34),
      );

      await tester.tap(find.byTooltip('Projects'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      await settle(tester);

      // Exactly one Host switcher on screen, anchored at bottom-left of drawer.
      expect(find.byType(HostMenu), findsOneWidget);
      expect(
        find.descendant(
          of: find.byType(WorkspaceSidebar),
          matching: find.byType(HostMenu),
        ),
        findsNothing,
      );
      expect(
        tester.getTopLeft(find.byType(BotsSection)).dy,
        tester.getTopLeft(find.byType(WorkspaceSidebar)).dy,
      );

      final phoneStatus = find.byType(PhoneStatus);
      expect(tester.getBottomLeft(phoneStatus).dy, lessThanOrEqualTo(844 - 34));
      final fixedTop = tester.getTopLeft(find.byType(HostMenu)).dy;
      final tooltip = tester.widget<Tooltip>(
        find.descendant(
          of: find.byType(HostMenu),
          matching: find.byType(Tooltip),
        ),
      );
      expect(tooltip.message, 'Connected to Studio PC');
      final dot = tester.widget<AleraStatusDot>(
        find.descendant(
          of: find.byType(HostMenu),
          matching: find.byType(AleraStatusDot),
        ),
      );
      expect(dot.active, isTrue);

      // Scrolling the long project list must not scroll HostMenu off-screen.
      await tester.scrollUntilVisible(
        find.text('project-16'),
        200,
        scrollable: find.descendant(
          of: find.byType(WorkspaceSidebar),
          matching: find.byWidgetPredicate(
            (widget) =>
                widget is Scrollable &&
                widget.axisDirection == AxisDirection.down,
          ),
        ),
      );
      await settle(tester);
      expect(find.text('project-16'), findsOneWidget);
      expect(tester.getTopLeft(find.byType(HostMenu)).dy, fixedTop);

      await _capture(tester, key, 'phone-drawer-safe-area.png');

      await tester.tap(find.byKey(const ValueKey('host-menu-trigger')));
      await settle(tester);

      final popup = find.byKey(const ValueKey('host-menu-popup'));
      expect(popup, findsOneWidget);
      expect(
        tester.getBottomLeft(popup).dy,
        lessThanOrEqualTo(tester.getTopLeft(phoneStatus).dy),
      );
      expect(find.text('Laptop'), findsOneWidget);
      expect(find.text('My Hosts'), findsOneWidget);

      await _capture(tester, key, 'phone-drawer-menu-open.png');

      await tester.tap(find.byKey(const ValueKey('host-menu-manage')));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      await settle(tester);
      expect(find.text('Hosts Root'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
      await tester.pump();
      container.dispose();
    },
  );
}
