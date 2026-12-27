import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/management_client.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_theme.dart';
import 'package:alera_web/src/features/management/application/management_access.dart';
import 'package:alera_web/src/features/management/presentation/bots_section.dart';
import 'package:alera_web/src/features/management/presentation/chat_tabs.dart';
import 'package:alera_web/src/features/management/presentation/group_chat_page.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

const _botId = '00000000-0000-4000-8000-000000000001';
const _home = '00000000-0000-4000-8000-000000000011';

class _Client extends Fake implements MobileRuntimeClient {
  _Client(this.mode);
  String mode;
  final calls = <String>[];
  final sent = StreamController<MobileRuntimeEvent>.broadcast();
  List<Object?> bots = [
    const ManagementBot(
      id: _botId,
      name: 'Scout',
      purpose: 'Watch CI',
      sessionIds: [_home],
      ownSessionIds: [_home],
      sharesPurpose: true,
    ).toJson(),
  ];

  static const _session = {
    'record': {
      'id': _home,
      'title': 'Scout',
      'provider': 'codex',
      'revision': 1,
      'archived': false,
    },
    'live': {'phase': 'stopped'},
  };

  @override
  Set<String> get runtimeCapabilities => {
    mobileManagementCapability,
    mobileBotsCapability,
    mobileRoomsCapability,
  };

  @override
  Stream<MobileRuntimeEvent> get events => sent.stream;

  @override
  Future<Object?> request(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async {
    final method = type.replaceFirst('mobile.management.', '');
    calls.add(method);
    return switch (method) {
      'access' => {
        'enabled': mode != 'disabled',
        'mode': mode,
        'canControl': mode == 'control' || mode == 'review',
        'canReview': mode == 'review',
        'providers': ['codex'],
        'defaultProvider': 'codex',
        'mcpEnabled': true,
      },
      'bots' || 'saveBots' => {
        'revision': 1,
        'bots': bots = payload['bots'] as List? ?? bots,
        'schedules': <Object?>[],
      },
      'sessions' => {
        'items': [_session],
      },
      'rooms' => {
        'rooms': [
          {'projectId': 'project', 'name': 'Alera'},
        ],
      },
      'sessionStatus' => _session,
      _ => {'items': <Object?>[], 'hasMore': false},
    };
  }
}

final _shown = ValueNotifier(true);

class _Layouts implements WorkbenchLayoutStore {
  @override
  String? read() => null;
  @override
  void write(String layout) {}
}

class _Connection(final MobileRuntimeClient client) extends HostConnection {
  @override
  Future<MobileRuntimeClient> build(String runtimeId) async => client;
}

Future<ProviderContainer> _pump(
  WidgetTester tester,
  _Client client,
  Widget page,
) async {
  tester.view
    ..physicalSize = const Size(1200, 800)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  _shown.value = true;
  final container = ProviderContainer(
    overrides: [
      hostConnectionProvider.overrideWith2((_) => _Connection(client)),
      workbenchLayoutStoreProvider.overrideWithValue(_Layouts()),
    ],
  );
  addTearDown(container.dispose);
  await tester.pumpWidget(
    UncontrolledProviderScope(
      container: container,
      child: MaterialApp(
        theme: buildAleraWebTheme(),
        home: Scaffold(
          body: ValueListenableBuilder(
            valueListenable: _shown,
            builder: (_, shown, _) => shown ? page : const SizedBox.shrink(),
          ),
        ),
      ),
    ),
  );
  await _settle(tester);
  return container;
}

/// Progress indicators and the access timer never settle on their own.
Future<void> _settle(WidgetTester tester) async {
  for (var i = 0; i < 8; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

final _bot = find.byKey(const ValueKey('bot-$_botId'));

/// Leaves the page at the end, which has to stop everything it started.
void _testPage(String name, Future<void> Function(WidgetTester) body) =>
    testWidgets(name, (tester) async {
      await body(tester);
      _shown.value = false;
      await _settle(tester);
    });

void main() {
  final page = Row(
    children: [
      const SizedBox(
        width: 300,
        child: BotsSection(runtimeId: 'runtime', maxListHeight: 400),
      ),
      Expanded(
        child: Column(
          children: [
            const ChatTabStrip(runtimeId: 'runtime'),
            Expanded(
              child: OpenChatPage(
                runtimeId: 'runtime',
                onOpenTerminal: (_, {tabId}) {},
              ),
            ),
          ],
        ),
      ),
    ],
  );
  const tab = ValueKey('chat-tab-$_home');

  _testPage('nothing is asked for without access', (tester) async {
    final client = _Client('disabled');
    await _pump(tester, client, page);
    expect(find.text(mobileManagementDisabledMessage), findsOneWidget);
    expect(client.calls.toSet(), {'access'});
  });

  _testPage('a Bot opens beside the list', (tester) async {
    await _pump(tester, _Client('control'), page);
    expect(_bot, findsOneWidget);
    await tester.tap(find.text('Scout').first);
    await _settle(tester);
    expect(_bot, findsOneWidget);
    expect(find.byKey(tab), findsOneWidget);
    expect(find.byKey(const ValueKey(_home)), findsOneWidget);
    // Closing the tab closes the view, not the chat.
    await tester.tap(
      find.descendant(of: find.byKey(tab), matching: find.byType(IconButton)),
    );
    await _settle(tester);
    expect(find.byKey(tab), findsNothing);
    expect(_bot, findsOneWidget);
  });

  _testPage('a Bot is pinned from its menu', (tester) async {
    final client = _Client('control');
    await _pump(tester, client, page);
    await tester.tap(_bot, buttons: kSecondaryButton);
    await _settle(tester);
    await tester.tap(find.text('Pin Bot'));
    await _settle(tester);
    expect((client.bots.single! as Map)['pinned'], isTrue);
  });

  _testPage('reading alone changes nothing', (tester) async {
    final client = _Client('readOnly');
    await _pump(tester, client, page);
    expect(find.textContaining('can only read'), findsOneWidget);
    await tester.tap(find.text('Scout').first, buttons: kPrimaryButton);
    await _settle(tester);
    expect(
      client.calls.toSet().intersection(mobileManagementControls),
      isEmpty,
    );
  });

  _testPage('everything private goes when access is taken back', (
    tester,
  ) async {
    final client = _Client('control');
    final container = await _pump(tester, client, page);
    client.mode = 'disabled';
    await tester.pump(const Duration(seconds: 3));
    await _settle(tester);
    expect(_bot, findsNothing);
    final access = container.read(managementAccessProvider('runtime').notifier);
    await expectLater(access.client.request('sessions'), throwsStateError);
  });

  _testPage('leaving the page stops asking and keeps drafts', (tester) async {
    final client = _Client('control');
    final container = await _pump(tester, client, page);
    final drafts = container.read(managementDraftsProvider('runtime'));
    _shown.value = false;
    await _settle(tester);
    client.calls.clear();
    await tester.pump(const Duration(seconds: 10));
    expect(client.calls, isEmpty);
    expect(container.read(managementDraftsProvider('runtime')), same(drafts));
  });

  _testPage('the group chat follows the Host', (tester) async {
    final client = _Client('control');
    await _pump(
      tester,
      client,
      GroupChatPage(
        runtimeId: 'runtime',
        onOpenTerminal: (_, {tabId}) {},
        onClose: () {},
      ),
    );
    expect(tester.takeException(), isNull);
    expect(client.calls, contains('rooms'));
    client.calls.clear();
    client.sent.add(.new('roomsChanged', const {'projectId': null}));
    await tester.pump(const Duration(seconds: 1));
    expect(
      client.calls.toSet().intersection({'rooms', 'roomMessages'}),
      isNotEmpty,
    );
  });

  _testPage('the group chat page switches to another chat and back', (
    tester,
  ) async {
    final client = _Client('control');
    await _pump(
      tester,
      client,
      GroupChatPage(
        runtimeId: 'runtime',
        onOpenTerminal: (_, {tabId}) {},
        onClose: () {},
      ),
    );
    expect(find.byType(ManagementRoomView), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey(_home)));
    await _settle(tester);
    expect(find.byType(ManagementRoomView), findsNothing);
    expect(
      find.byKey(const ValueKey('management-agent-input-$_home')),
      findsOneWidget,
    );
    await tester.tap(find.byKey(const Key('management-room-entrance')));
    await _settle(tester);
    expect(find.byType(ManagementRoomView), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  _testPage('the group chat asks for no lead when it can only read', (
    tester,
  ) async {
    final client = _Client('readOnly');
    await _pump(
      tester,
      client,
      GroupChatPage(
        runtimeId: 'runtime',
        onOpenTerminal: (_, {tabId}) {},
        onClose: () {},
      ),
    );
    expect(client.calls, contains('rooms'));
    expect(
      client.calls.toSet().intersection(mobileManagementControls),
      isEmpty,
    );
    expect(tester.takeException(), isNull);
  });
}
