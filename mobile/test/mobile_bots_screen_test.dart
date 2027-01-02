import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/hosts/application/host_providers.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/management_agent/domain/mobile_management_policy.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/management_slow_note.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_bots_screen.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_agent_sheet.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/memory_host_repository.dart';

const _botId = '00000000-0000-4000-8000-000000000001';
const _home = '00000000-0000-4000-8000-000000000011';
const _second = '00000000-0000-4000-8000-000000000012';
final _host = PairedHostProfile(
  id: 'host',
  displayName: 'Desk',
  endpoint: 'ws://localhost',
  runtimeId: 'runtime',
  deviceId: 'phone',
  pairedAt: DateTime.utc(2026),
);

class _Runtime implements MobileRuntimeClient {
  _Runtime({this.mode = 'control', this.supported = true});

  String mode;
  final bool supported;
  bool usable = true;

  @override
  DateTime? lastActivityAt;

  /// Thrown instead of the answer to an access check.
  Object? accessFailure;

  /// Holds back an answer the Host already gave.
  Future<void>? accessDelay;

  /// Whether the Host says when access changed.
  bool tellsOfChanges = false;
  final _events = StreamController<MobileRuntimeEvent>.broadcast();
  void tellOfChange() =>
      _events.add(const MobileRuntimeEvent(mobileManagementAccessChanged, {}));
  @override
  Stream<MobileRuntimeEvent> get events => _events.stream;
  int revision = 1;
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
  final schedules = <ManagementJson>[];
  final sessions = <String, ManagementJson>{
    _home: {
      'id': _home,
      'title': 'Scout',
      'provider': 'codex',
      'revision': 1,
      'archived': false,
    },
  };
  final calls = <(String, ManagementJson)>[];

  List<ManagementJson> sent(String method) => [
    for (final (name, payload) in calls)
      if (name == method) payload,
  ];

  ManagementJson _row(String id) => {
    'record': sessions[id],
    'live': <String, Object?>{},
  };

  @override
  bool get isConnectionUsable => usable;
  @override
  Set<String> get runtimeCapabilities => {
    mobileManagementCapability,
    if (supported) mobileBotsCapability,
    if (tellsOfChanges) mobileManagementAccessEventsCapability,
  };

  @override
  Future<Object?> request(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async {
    final method = type.replaceFirst('mobile.management.', '');
    calls.add((method, payload));
    final document = {
      'revision': revision,
      'bots': bots,
      'schedules': schedules,
    };
    switch (method) {
      case 'access':
        if (accessFailure case final failure?) throw failure;
        final mode = this.mode;
        if (accessDelay case final delay?) await delay;
        return {
          'enabled': mode != 'disabled',
          'mode': mode,
          'canControl': mode == 'control',
          'canReview': false,
          'providers': ['codex', 'claude'],
          'defaultProvider': 'codex',
          'mcpEnabled': true,
        };
      case 'bots':
        return document;
      case 'saveBots':
        bots = payload['bots']! as List;
        return {...document, 'bots': bots, 'revision': ++revision};
      case 'saveBotSchedule':
        schedules.add(payload);
        return document;
      case 'sessions':
        return {
          'items': [for (final id in sessions.keys) _row(id)],
        };
      case 'createBotSession':
        final id = payload['managementSessionId']! as String;
        sessions[id] = {
          'id': id,
          'title': 'New',
          'provider': 'codex',
          'revision': 1,
          'archived': false,
        };
        return _row(id);
      case 'switchAgent':
        final id = payload['managementSessionId']! as String;
        sessions[id] = {
          ...sessions[id]!,
          'provider': payload['provider'],
          'revision': 2,
        };
        return _row(id);
      case 'sessionStatus':
        return _row(payload['managementSessionId']! as String);
      default:
        return {'items': <Object?>[], 'hasMore': false};
    }
  }

  @override
  Object? noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Connection extends HostConnectionController {
  _Connection(this.client);
  final MobileRuntimeClient client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
  void show(AsyncValue<MobileRuntimeClient> next) => state = next;
}

Future<void> _pump(
  WidgetTester tester,
  _Runtime runtime, {
  Widget? page,
}) async {
  tester.view
    ..physicalSize = const Size(400, 820)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final hosts = MemoryHostRepository();
  await hosts.savePairedHost(_host, 'token');
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostRepositoryProvider.overrideWithValue(hosts),
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(runtime),
        ),
      ],
      child: MaterialApp(
        theme: buildAleraMobileDarkTheme(),
        home:
            page ??
            MobileBotsScreen(host: _host, memory: ManagementSessionMemory()),
      ),
    ),
  );
  await _settle(tester);
}

/// Progress indicators and the access timer never settle on their own.
Future<void> _settle(WidgetTester tester) async {
  for (var i = 0; i < 8; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

Future<void> _choose(WidgetTester tester, Finder menu, String action) async {
  await tester.tap(menu);
  await _settle(tester);
  await tester.tap(find.text(action));
  await _settle(tester);
}

final _bot = find.byKey(const ValueKey('mobile-bot-$_botId'));

/// Pumps until the access was asked for once more. A fixed time may hold two
/// checks, as their timer runs while the page is opened.
Future<void> _nextCheck(WidgetTester tester, _Runtime runtime) async {
  int checks() => runtime.calls.where((call) => call.$1 == 'access').length;
  final before = checks();
  for (var i = 0; i < 100 && checks() == before; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
  await tester.pump();
  expect(checks(), before + 1);
}

void main() {
  testWidgets('a Bot opens its own chat, and back returns to the list', (
    tester,
  ) async {
    final runtime = _Runtime();
    runtime.sessions[_second] = {...runtime.sessions[_home]!, 'id': _second};
    runtime.bots = [
      const ManagementBot(
        id: _botId,
        name: 'Scout',
        purpose: 'Watch CI',
        sessionIds: [_home, _second],
        ownSessionIds: [_home, _second],
        sharesPurpose: true,
      ).toJson(),
    ];
    await _pump(tester, runtime);
    expect(find.text('Watch CI'), findsOneWidget);
    await tester.tap(_bot);
    await _settle(tester);
    final panel = tester.widget<ManagementAgentPanel>(
      find.byType(ManagementAgentPanel),
    );
    expect(panel.onlySessionId, _home);
    expect(runtime.sent('createBotSession'), isEmpty);
    expect(runtime.sent('startSession'), isEmpty);

    expect(find.byTooltip('Chat Actions'), findsNothing);
    await tester.tap(find.byTooltip('Session options'));
    await _settle(tester);
    expect(find.text('Remove Chat'), findsOneWidget);
    await tester.binding.handlePopRoute();
    await _settle(tester);
    await tester.binding.handlePopRoute();
    await _settle(tester);
    await _choose(tester, find.byTooltip('Chat Actions').last, 'Change Agent');
    await tester.tap(find.byKey(const ValueKey('mobile-bot-agent-claude')));
    await _settle(tester);
    expect(runtime.sent('switchAgent').single, {
      'managementSessionId': _second,
      'expectedRevision': 1,
      'provider': 'claude',
    });
    expect(_bot, findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the chat stays in place while the page updates around it', (
    tester,
  ) async {
    final runtime = _Runtime();
    await _pump(tester, runtime);
    await tester.tap(_bot);
    await _settle(tester);
    final chat = tester.state(find.byType(ManagementAgentPanel));
    final field = find.byKey(const ValueKey('management-agent-input-$_home'));
    await tester.tap(field);
    await _settle(tester);
    // The keyboard opens, and the page asks the computer for news.
    tester.view.viewInsets = const FakeViewPadding(bottom: 320);
    await _settle(tester);
    await tester.pump(const Duration(seconds: 5));
    await _settle(tester);
    expect(tester.state(find.byType(ManagementAgentPanel)), same(chat));
    // Choosing a photo puts the app in the background.
    for (final state in const [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.paused,
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      tester.binding.handleAppLifecycleStateChanged(state);
      await tester.pump(const Duration(milliseconds: 100));
    }
    await _settle(tester);
    expect(tester.state(find.byType(ManagementAgentPanel)), same(chat));
    expect(tester.testTextInput.isVisible, isTrue);
  });

  testWidgets('a new Bot leaves its Agent to the computer', (tester) async {
    final runtime = _Runtime();
    await _pump(tester, runtime);
    await tester.tap(find.byKey(const Key('mobile-bot-new')));
    await _settle(tester);
    await tester.enterText(find.byKey(const Key('mobile-bot-name')), 'Writer');
    await tester.pump();
    await tester.tap(find.byKey(const Key('mobile-bot-save')));
    await _settle(tester);
    final saved = ManagementBot.fromJson(runtime.bots.first);
    expect(saved.name, 'Writer');
    expect(saved.sharesPurpose, isTrue);
    expect(runtime.sent('createBotSession').single, {
      'botId': saved.id,
      'managementSessionId': saved.sessionIds.single,
    });
    expect(
      tester
          .widget<ManagementAgentPanel>(find.byType(ManagementAgentPanel))
          .onlySessionId,
      saved.sessionIds.single,
    );
  });

  testWidgets('schedules can be added from the phone', (tester) async {
    final runtime = _Runtime();
    await _pump(tester, runtime);
    await _choose(tester, find.byTooltip('Bot Actions'), 'Schedules');
    await tester.tap(find.byKey(const Key('management-bot-schedule-new')));
    await _settle(tester);
    await tester.enterText(
      find.byKey(const Key('management-bot-schedule-name')),
      'Morning',
    );
    await tester.enterText(
      find.byKey(const Key('management-bot-schedule-task')),
      'Summarize.',
    );
    await tester.pump();
    final save = find.byKey(const Key('management-bot-schedule-save'));
    await tester.ensureVisible(save);
    await tester.tap(save);
    await _settle(tester);
    expect(runtime.sent('saveBotSchedule').single['botId'], _botId);
    expect(find.text('Morning'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a read-only phone sees Bots but cannot change them', (
    tester,
  ) async {
    final runtime = _Runtime(mode: 'readOnly');
    await _pump(tester, runtime);
    expect(_bot, findsOneWidget);
    expect(find.byKey(const Key('mobile-bot-new')), findsNothing);
    expect(find.byTooltip('Bot Actions'), findsNothing);
    await tester.tap(_bot);
    await _settle(tester);
    expect(find.byType(ManagementAgentPanel), findsOneWidget);
    expect(find.byTooltip('Chat Actions'), findsNothing);
    expect(runtime.sent('saveBots'), isEmpty);
  });

  testWidgets('disabled access and older Hosts are explained', (tester) async {
    await _pump(tester, _Runtime(mode: 'disabled'));
    expect(find.textContaining('Enable paired mobile'), findsOneWidget);
    expect(_bot, findsNothing);
    await tester.pumpWidget(const SizedBox());
    await _pump(tester, _Runtime(supported: false));
    expect(find.textContaining('Update Alera'), findsOneWidget);
  });

  testWidgets('access taken back removes what was shown', (tester) async {
    final runtime = _Runtime();
    await _pump(tester, runtime);
    await tester.tap(_bot);
    await _settle(tester);
    runtime.mode = 'disabled';
    await tester.pump(const Duration(seconds: 4));
    await _settle(tester);
    expect(find.byType(ManagementAgentPanel), findsNothing);
    expect(find.textContaining('Enable paired mobile'), findsOneWidget);
  });

  testWidgets('a Host that tells of changes is asked at once and else rarely', (
    tester,
  ) async {
    final runtime = _Runtime()..tellsOfChanges = true;
    await _pump(tester, runtime);
    // The first check may belong to a connection that was only just made.
    await tester.pump(const Duration(seconds: 4));
    await _settle(tester);
    runtime.calls.clear();
    await tester.pump(const Duration(seconds: 30));
    await _settle(tester);
    expect(runtime.sent('access'), isEmpty);
    runtime
      ..mode = 'disabled'
      ..tellOfChange();
    await _settle(tester);
    expect(_bot, findsNothing);
    expect(find.textContaining('Enable paired mobile'), findsOneWidget);

    // One that was missed is found later.
    runtime.mode = 'control';
    await tester.pump(const Duration(seconds: 45));
    await _settle(tester);
    expect(_bot, findsOneWidget);

    runtime
      ..accessFailure = TimeoutException('no answer')
      ..tellOfChange();
    await _settle(tester);
    runtime
      ..accessFailure = null
      ..calls.clear();
    await tester.pump(const Duration(seconds: 3));
    await _settle(tester);
    expect(runtime.sent('access'), hasLength(1));
  });

  testWidgets('a change during a check is not missed', (tester) async {
    final runtime = _Runtime()..tellsOfChanges = true;
    await _pump(tester, runtime);
    final answer = Completer<void>();
    runtime
      ..accessDelay = answer.future
      ..tellOfChange();
    await _settle(tester);
    runtime
      ..mode = 'disabled'
      ..tellOfChange()
      ..accessDelay = null;
    await _settle(tester);
    expect(_bot, findsOneWidget);
    answer.complete();
    await _settle(tester);
    expect(_bot, findsNothing);
  });

  testWidgets('a long outage keeps the chat and what was typed', (
    tester,
  ) async {
    final runtime = _Runtime();
    await _pump(tester, runtime);
    await tester.tap(_bot);
    await _settle(tester);
    final chat = tester.state(find.byType(ManagementAgentPanel));
    final field = find.byKey(const ValueKey('management-agent-input-$_home'));
    await tester.enterText(field, 'half a thought');
    final connection = ProviderScope.containerOf(
      tester.element(find.byType(MobileBotsScreen)),
    ).read(hostConnectionControllerProvider(_host.id).notifier) as _Connection;
    runtime.usable = false;
    for (var attempt = 0; attempt < 3; attempt++) {
      connection.show(
        const AsyncError(RuntimeConnectionLost(), StackTrace.empty),
      );
      await tester.pump(const Duration(seconds: 10));
      connection.show(const AsyncLoading());
      await tester.pump(const Duration(seconds: 10));
    }
    await _settle(tester);
    expect(
      find.byKey(const Key('management-offline-send-note')),
      findsOneWidget,
    );
    expect(find.text('Disconnected · cached history only'), findsNothing);
    expect(tester.state(find.byType(ManagementAgentPanel)), same(chat));

    connection.show(AsyncData(_Runtime()));
    await tester.pump(const Duration(seconds: 1));
    await _settle(tester);
    expect(find.text('Disconnected · cached history only'), findsNothing);
    expect(tester.state(find.byType(ManagementAgentPanel)), same(chat));
    expect(find.text('half a thought'), findsOneWidget);
  });

  testWidgets('a slow network keeps the chat and what was typed', (
    tester,
  ) async {
    final runtime = _Runtime();
    await _pump(tester, runtime);
    await tester.tap(_bot);
    await _settle(tester);
    final chat = tester.state(find.byType(ManagementAgentPanel));
    final field = find.byKey(const ValueKey('management-agent-input-$_home'));
    await tester.enterText(field, 'half a thought');
    for (final failure in [
      TimeoutException('no answer'),
      StateError('The runtime host is busy. Retry the request.'),
    ]) {
      runtime.accessFailure = failure;
      await tester.pump(const Duration(seconds: 4));
      await _settle(tester);
      expect(tester.state(find.byType(ManagementAgentPanel)), same(chat));
      expect(find.text('half a thought'), findsOneWidget);
      runtime.accessFailure = null;
      await tester.pump(const Duration(seconds: 4));
      await _settle(tester);
      expect(tester.state(find.byType(ManagementAgentPanel)), same(chat));
      expect(find.text('half a thought'), findsOneWidget);
    }
    runtime.accessFailure = StateError('Unauthorized');
    await tester.pump(const Duration(seconds: 4));
    await _settle(tester);
    expect(find.byType(ManagementAgentPanel), findsNothing);
  });

  testWidgets('one late check with data arriving keeps the page usable', (
    tester,
  ) async {
    final runtime = _Runtime();
    await _pump(tester, runtime);
    await tester.tap(_bot);
    await _settle(tester);
    runtime
      ..accessFailure = TimeoutException('no answer')
      ..lastActivityAt = DateTime.now().toUtc().add(const Duration(hours: 1));
    await _nextCheck(tester, runtime);
    expect(find.text(mobileManagementSlowMessage), findsOneWidget);
    expect(find.text('Disconnected · cached history only'), findsNothing);

    // The second one in a row stops what needs permission.
    await _nextCheck(tester, runtime);
    expect(find.byType(ManagementSlowNote), findsOneWidget);
    expect(
      tester.widget<ManagementSlowNote>(find.byType(ManagementSlowNote)).slow,
      isFalse,
    );
  });

  testWidgets('Management Agent still opens behind the same check', (
    tester,
  ) async {
    Widget sheet() => Scaffold(
      body: MobileManagementAgentSheet(
        host: _host,
        memory: ManagementSessionMemory(),
      ),
    );
    await _pump(tester, _Runtime(supported: false), page: sheet());
    expect(
      tester
          .widget<ManagementAgentPanel>(find.byType(ManagementAgentPanel))
          .onlySessionId,
      isNull,
    );
    await tester.pumpWidget(const SizedBox());
    await _pump(tester, _Runtime(mode: 'disabled'), page: sheet());
    expect(find.byType(ManagementAgentPanel), findsNothing);
  });

  testWidgets('Management Agent gives its height to the messages', (
    tester,
  ) async {
    final selector = find.byKey(const Key('management-session-selector'));
    final input = find.descendant(
      of: find.byType(ManagementAgentPanel),
      matching: find.byType(TextField),
    );
    double room() =>
        tester.getTopLeft(input).dy - tester.getBottomLeft(selector).dy;
    double height() => tester.getSize(find.byType(ManagementAgentPanel)).height;

    await _pump(
      tester,
      _Runtime(supported: false),
      page: Scaffold(
        body: Builder(
          builder: (context) => TextButton(
            onPressed: () => showMobileManagementAgent(
              context,
              _host,
              ManagementSessionMemory(),
            ),
            child: const Text('Open'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open'));
    await _settle(tester);
    expect(height(), greaterThan(780));
    expect(room(), greaterThan(540));

    await tester.tap(find.byTooltip('Compact panel'));
    await _settle(tester);
    expect(height(), lessThan(600));
    tester.view.viewInsets = const FakeViewPadding(bottom: 320);
    await _settle(tester);
    expect(height(), greaterThan(460));
    tester.view.viewInsets = FakeViewPadding.zero;

    tester.view.physicalSize = const Size(320, 640);
    await _settle(tester);
    expect(tester.takeException(), isNull);

    await tester.tap(selector);
    await _settle(tester);
    expect(find.byTooltip('Refresh'), findsOneWidget);
    await tester.tap(find.byTooltip('Collapse'));
    await _settle(tester);
    expect(find.byType(ManagementAgentPanel), findsNothing);
    expect(tester.takeException(), isNull);
  });
}
