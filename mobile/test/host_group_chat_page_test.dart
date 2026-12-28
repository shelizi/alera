import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/app_navigation.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_agent_sheet.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_page.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/runtime_workspaces_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'session_chat_entrance_test.dart'
    show ChatHost, end, entrance, host, panel, settle, show;

final page = find.byType(MobileManagementPage);
Finder section(String name) => find.byKey(ValueKey('host-section-$name'));
Finder get words =>
    find.descendant(of: panel, matching: find.byType(TextField)).last;

/// The Host from the list, as after a tap on its card.
Future<void> openHost(
  WidgetTester tester, {
  ChatHost? chat,
  Size size = const Size(400, 820),
  MobileHostSection? initial,
}) async {
  await show(tester, chat: chat, size: size);
  final navigator = aleraNavigatorKey.currentState!
    ..popUntil((route) => route.isFirst);
  unawaited(
    navigator.push(
      MaterialPageRoute<void>(
        builder: (_) => initial == null
            ? RuntimeWorkspacesScreen(host: host)
            : RuntimeWorkspacesScreen(host: host, initialSection: initial),
      ),
    ),
  );
  await settle(tester);
  await settle(tester);
}

/// Only answers when it may be used.
class _DeniedHost extends ChatHost {
  @override
  Future<Object?> request(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async => type.endsWith('.access')
      ? {
          'enabled': false,
          'mode': 'disabled',
          'canControl': false,
          'canReview': false,
          'mcpEnabled': false,
        }
      : super.request(type, payload, timeout);
}

void main() {
  for (final size in [const Size(400, 820), const Size(320, 640)]) {
    testWidgets('a Host opens with its group chat from edge to edge at $size', (
      tester,
    ) async {
      await openHost(tester, size: size);
      expect(find.text('Done a'), findsOneWidget);
      expect(find.byType(MobileManagementAgentSheet), findsNothing);
      expect(find.byType(AppBar).hitTestable(), findsNothing);
      final chat = tester.getRect(panel);
      final bar = tester.getRect(section('chat'));
      expect(chat.top, 0);
      expect(chat.left, 0);
      expect(chat.width, size.width);
      expect(chat.bottom, closeTo(bar.top, 2));
      expect(bar.left, 0, reason: 'the first of the sections');
      expect(
        tester.getRect(section('quotas')).right,
        size.width,
        reason: 'nothing floats beside them',
      );
      expect(find.byTooltip('Collapse'), findsNothing);
      expect(find.byTooltip('Expand panel'), findsNothing);
      expect(find.byTooltip('Compact panel'), findsNothing);

      tester.view.viewInsets = const FakeViewPadding(bottom: 260);
      await settle(tester);
      expect(
        tester.getRect(panel).bottom,
        closeTo(size.height - 260, 1),
        reason: 'a keyboard leaves no gap above it',
      );
      expect(tester.getRect(words).bottom, lessThan(size.height - 260));
      expect(tester.takeException(), isNull);
      tester.view.viewInsets = FakeViewPadding.zero;
      await settle(tester);

      await tester.tap(find.byType(BackButton));
      await settle(tester);
      expect(find.text('List'), findsOneWidget);
      await end(tester);
    });
  }

  testWidgets('beside a terminal it is the same chat', (tester) async {
    await openHost(tester);
    await tester.enterText(words, 'from the page');
    await settle(tester);
    aleraNavigatorKey.currentState!.push(
      MaterialPageRoute<void>(
        builder: (_) => WorkspaceTabsScreen(
          hostId: host.id,
          workspace: _workspace,
          initialTabId: 'a',
        ),
      ),
    );
    await settle(tester);
    expect(entrance.hitTestable(), findsOneWidget);
    await tester.tap(entrance.hitTestable());
    await settle(tester);
    expect(find.byType(MobileManagementAgentSheet), findsOneWidget);
    expect(
      find.byType(ManagementAgentPanel, skipOffstage: false),
      findsOneWidget,
      reason: 'only one of them writes',
    );
    expect(tester.widget<TextField>(words).controller!.text, 'from the page');
    await tester.enterText(words, 'from the terminal');
    await settle(tester);
    Navigator.of(tester.element(panel)).pop();
    await settle(tester);
    aleraNavigatorKey.currentState!.pop();
    await settle(tester);
    expect(page, findsOneWidget);
    expect(
      tester.widget<TextField>(words).controller!.text,
      'from the terminal',
    );
    await end(tester);
  });

  testWidgets('another section and back keeps what was written', (
    tester,
  ) async {
    await openHost(tester);
    await tester.enterText(words, 'half a thought');
    await tester.tap(section('workspaces'));
    await settle(tester);
    expect(page.hitTestable(), findsNothing);
    await tester.tap(section('chat'));
    await settle(tester);
    expect(tester.widget<TextField>(words).controller!.text, 'half a thought');
    await end(tester);
  });

  testWidgets('its section counts what waits and leads there', (tester) async {
    final chat = ChatHost(waiting: 2);
    await openHost(tester, chat: chat, initial: MobileHostSection.workspaces);
    expect(
      find.descendant(of: section('chat'), matching: find.text('2')),
      findsOneWidget,
    );
    await tester.tap(section('chat'));
    await settle(tester);
    expect(find.text('Done a'), findsNothing);
    // Once more leads back from a conversation to the group.
    chat.waiting = 0;
    await tester.pump(const Duration(seconds: 4));
    await settle(tester);
    await tester.tap(section('chat'));
    await settle(tester);
    expect(find.text('Done a'), findsOneWidget);
    await end(tester);
  });

  for (final (name, chat) in [
    ('an older Host', ChatHost(offers: false)),
    ('a Host that denies it', _DeniedHost()),
  ]) {
    testWidgets('$name opens with its workspaces', (tester) async {
      await openHost(tester, chat: chat);
      expect(page.hitTestable(), findsNothing);
      expect(find.byTooltip('Host management').hitTestable(), findsOneWidget);
      // Whoever chooses it is told why there is none.
      await tester.tap(section('chat'));
      await settle(tester);
      expect(page.hitTestable(), findsOneWidget);
      expect(panel, findsNothing);
      await end(tester);
    });
  }
}

const _workspace = WorkspaceSummary(
  id: 'workspace-1',
  projectId: 'project-1',
  name: 'Tree',
  path: '/repo',
);
