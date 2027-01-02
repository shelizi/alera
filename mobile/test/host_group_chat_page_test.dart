import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/app_navigation.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_bots_screen.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_agent_sheet.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_page.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/runtime_workspaces_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'session_chat_entrance_test.dart'
    show ChatHost, end, entrance, host, lead, panel, settle, show;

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

const _quiet = '00000000-0000-4000-8000-000000000002';
const _idle = '00000000-0000-4000-8000-000000000003';

/// Has conversations, of which the last one waits for two approvals.
class _TalkHost extends ChatHost {
  _TalkHost() : super(waiting: 2);

  static Map<String, Object?> _row(String id, String title) => {
    'record': {
      'id': id,
      'title': title,
      'provider': 'codex',
      'updatedAt': '2026-12-27T10:00:00Z',
      'createdAt': '2026-12-27T10:00:00Z',
      'revision': 1,
    },
    'live': {'phase': 'stopped'},
  };

  @override
  Future<Object?> request(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async {
    if (type.endsWith('.sessions')) {
      return {
        'items': [
          _row(_idle, 'Idle'),
          _row(_quiet, 'Quiet'),
          _row(lead, 'Waits'),
        ],
      };
    }
    return super.request(type, payload, timeout);
  }
}

class _BotHost extends ChatHost {
  @override
  Set<String> get runtimeCapabilities => {
    ...super.runtimeCapabilities,
    mobileBotsCapability,
  };
}

void main() {
  testWidgets('a link in the chat of a Bot leads to the group chat', (
    tester,
  ) async {
    final chat = _BotHost();
    await openHost(tester, chat: chat);
    final there = find.byKey(const Key('management-room-seeking'));
    for (var visit = 0; visit < 2; visit++) {
      await tester.tap(section('workspaces'));
      await settle(tester);
      await tester.tap(find.byKey(const Key('open-mobile-bots')));
      await settle(tester);
      expect(page.hitTestable(), findsNothing);
      chat.asked.clear();
      tester
          .widget<MobileBotsScreen>(find.byType(MobileBotsScreen))
          .onRoomMessage!(visit == 0 ? 'message-a' : 'gone');
      await settle(tester);
      await settle(tester);
      expect(find.byType(MobileBotsScreen), findsNothing);
      expect(find.text('Done a').hitTestable(), findsOneWidget);
      expect(there, findsNothing);
      // One that is not there is asked for.
      expect(chat.asked.contains('roomRelations'), visit == 1);
    }
    expect(
      find.text('The message could not be shown. Try again.'),
      findsOneWidget,
    );
    await end(tester);
  });

  for (final size in [const Size(400, 820), const Size(320, 640)]) {
    testWidgets('a Host opens with its group chat from edge to edge at $size', (
      tester,
    ) async {
      await openHost(tester, size: size);
      // The newest report, which the chat opens at. Older ones may be above.
      expect(find.text('Done c').hitTestable(), findsOneWidget);
      expect(find.byType(MobileManagementAgentSheet), findsNothing);
      expect(find.byType(AppBar).hitTestable(), findsNothing);
      final chat = tester.getRect(panel);
      final bar = tester.getRect(section('chat'));
      expect(chat.top, 0);
      expect(chat.left, 0);
      expect(chat.width, size.width);
      expect(chat.bottom, closeTo(bar.top, 2));
      expect(bar.left, 0, reason: 'the first of the sections');
      // On the narrowest phone the bar scrolls rather than cut a word.
      expect(
        tester.getRect(section('quotas')).right,
        greaterThanOrEqualTo(size.width),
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

  testWidgets('its section counts unread messages until they are read', (
    tester,
  ) async {
    final chat = _TalkHost()..unread = 3;
    await openHost(tester, chat: chat, initial: MobileHostSection.workspaces);
    Finder number(String text) =>
        find.descendant(of: section('chat'), matching: find.text(text));
    expect(number('3'), findsOneWidget, reason: 'not the approvals');
    chat
      ..unread = 5
      ..changed();
    await tester.pump(const Duration(milliseconds: 500));
    await settle(tester);
    expect(number('5'), findsOneWidget);
    await tester.tap(section('chat'));
    await settle(tester);
    await tester.pump(const Duration(milliseconds: 500));
    await settle(tester);
    expect(find.text('Done a'), findsOneWidget);
    expect(chat.unread, 0);
    expect(number('5'), findsNothing);
    await end(tester);
  });

  testWidgets('above a terminal nothing is counted until it is seen again', (
    tester,
  ) async {
    final chat = ChatHost();
    await openHost(tester, chat: chat, initial: MobileHostSection.workspaces);
    unawaited(
      aleraNavigatorKey.currentState!.push(
        MaterialPageRoute<void>(builder: (_) => const Scaffold()),
      ),
    );
    await settle(tester);
    chat.asked.clear();
    chat
      ..unread = 4
      ..changed();
    await tester.pump(const Duration(seconds: 1));
    expect(chat.asked, isNot(contains('rooms')));
    aleraNavigatorKey.currentState!.pop();
    await settle(tester);
    expect(
      find.descendant(of: section('chat'), matching: find.text('4')),
      findsOneWidget,
    );
    await end(tester);
  });

  testWidgets('the list of conversations tells which one waits', (
    tester,
  ) async {
    final chat = _TalkHost();
    await openHost(tester, chat: chat);
    expect(find.text('Done a'), findsOneWidget);
    final badge = find.byKey(const Key('management-sessions-waiting'));
    expect(
      find.descendant(of: badge, matching: find.text('2')),
      findsOneWidget,
    );
    // A result of the other one is new since the page was opened.
    chat.results = [
      {
        'managementSessionId': _quiet,
        'actionId': '00000000-0000-4000-8000-0000000000aa',
        'status': 'delivered',
        'taskStatus': 'turnEnded',
        'taskSuccessVerified': false,
      },
    ];
    await tester.pump(const Duration(seconds: 4));
    await settle(tester);
    expect(
      find.descendant(of: badge, matching: find.text('3')),
      findsOneWidget,
    );

    final list = find.byKey(const Key('management-session-selector'));
    await tester.tap(list);
    await settle(tester);
    Finder row(String id) => find.byKey(ValueKey(id));
    Finder mark(String id) => find.byKey(ValueKey(('waiting', id)));
    expect(tester.widget<Text>(mark(lead)).data, '2 waiting');
    expect(tester.widget<Text>(mark(_quiet)).data, '1 new results');
    expect(mark(_idle), findsNothing);
    expect(
      tester.getTopLeft(row(lead)).dy,
      lessThan(tester.getTopLeft(row(_idle)).dy),
      reason: 'whoever waits is listed first',
    );

    // Reading it is enough for a result. The group is one tap away.
    await tester.tap(row(_quiet));
    await settle(tester);
    expect(find.text('Done a'), findsNothing);
    expect(
      find.descendant(of: badge, matching: find.text('2')),
      findsOneWidget,
    );
    await tester.tap(section('chat'));
    await settle(tester);
    expect(find.text('Done a'), findsOneWidget);
    expect(
      find.descendant(of: badge, matching: find.text('2')),
      findsOneWidget,
      reason: 'a decision still waits',
    );

    // Also from the list, and from another section.
    await tester.tap(list);
    await settle(tester);
    expect(find.text('Done a').hitTestable(), findsNothing);
    await tester.tap(section('chat'));
    await settle(tester);
    expect(find.text('Done a').hitTestable(), findsOneWidget);
    await tester.tap(list);
    await settle(tester);
    await tester.tap(row(lead));
    await settle(tester);
    expect(find.text('Done a'), findsNothing);
    await tester.tap(section('workspaces'));
    await settle(tester);
    await tester.tap(section('chat'));
    await settle(tester);
    expect(find.text('Done a').hitTestable(), findsOneWidget);
    expect(tester.takeException(), isNull);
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
