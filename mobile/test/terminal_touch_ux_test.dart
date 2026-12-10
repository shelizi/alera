import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_accessory_layout_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_session_controller.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_compose_draft.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_tab_view.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';
import 'support/memory_accessory_layout_repository.dart';

class _PendingClient extends FakeTerminalClient {
  Completer<void>? ack;
  @override
  Future<void> writeTerminal(
    String sessionId,
    List<int> bytes, {
    bool bracketedPaste = false,
    bool deferredEnter = false,
  }) async {
    await super.writeTerminal(
      sessionId,
      bytes,
      bracketedPaste: bracketedPaste,
      deferredEnter: deferredEnter,
    );
    await ack?.future;
  }
}

Finder get _field => find.byWidgetPredicate(
  (w) => w is TextField && w.decoration?.hintText == 'Type a command',
);

Future<void> _mount(
  WidgetTester tester,
  FakeTerminalClient client, {
  bool tabs = false,
}) async {
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(tester.view.resetViewInsets);
  addTearDown(client.dispose);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        terminalClientProvider('host-1').overrideWith((_) async => client),
        workspaceClientProvider('host-1').overrideWith((_) async => client),
        accessoryLayoutRepositoryProvider.overrideWithValue(
          MemoryAccessoryLayoutRepository(),
        ),
      ],
      child: MaterialApp(
        theme: buildAleraMobileDarkTheme(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(1.25)),
          child: child!,
        ),
        home: tabs
            ? const WorkspaceTabsScreen(
                hostId: 'host-1',
                initialTabId: 'tab-1',
                workspace: WorkspaceSummary(
                  id: 'workspace-1',
                  projectId: 'project-1',
                  name: 'Workspace',
                  path: '/repo',
                ),
              )
            : const Scaffold(
                body: TerminalTabView(
                  hostId: 'host-1',
                  workspaceId: 'workspace-1',
                  tabId: 'tab-1',
                ),
              ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.ensureVisible(finder);
  await tester.pumpAndSettle();
  expect(finder.hitTestable(), findsOneWidget);
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  test(
    'a new draft edited while a write is pending survives acknowledgement',
    () async {
      final model = TerminalComposeDraft(const TextEditingValue(text: 'first'));
      final gate = Completer<void>();
      var requests = 0;
      final sent = model.send((text, {required withEnter}) async {
        requests++;
        expect(text, 'first');
        await gate.future;
      }, withEnter: true);
      expect(model.sending, isTrue);
      await model.send((_, {required withEnter}) async {
        requests++;
      }, withEnter: true);
      model.update(const TextEditingValue(text: 'new draft'));
      gate.complete();
      await sent;
      expect(requests, 1);
      expect(model.value.text, 'new draft');
      expect(model.sending, isFalse);
      expect(model.unconfirmed, isFalse);
    },
  );

  testWidgets(
    'shortcut palette is reachable on a narrow phone and sends only explicitly chosen chords',
    (tester) async {
      final client = FakeTerminalClient()
        ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal')];
      await _mount(tester, client);
      await tester.enterText(_field, 'draft stays intact');
      tester.view.viewInsets = const FakeViewPadding(bottom: 240);
      await tester.pumpAndSettle();
      expect(
        find.byTooltip('More terminal keys').hitTestable(),
        findsOneWidget,
      );
      expect(
        tester.getBottomRight(find.byTooltip('More terminal keys')).dy,
        lessThan(500),
      );
      await _tap(tester, find.byTooltip('More terminal keys'));
      tester.view.resetViewInsets();
      await tester.pumpAndSettle();
      expect(find.text('Send terminal shortcut'), findsOneWidget);
      await _tap(tester, find.text('Ctrl'));
      await _tap(
        tester,
        find.byKey(const ValueKey('shortcut-palette-arrowUp')),
      );
      expect(client.writes, isEmpty);
      await _tap(tester, find.text('Send Ctrl+↑'));
      expect(client.writes, [
        [0x1b, 0x5b, 0x31, 0x3b, 0x35, 0x41],
      ]);
      expect(
        tester.widget<TextField>(_field).controller!.text,
        'draft stays intact',
      );
      await _tap(tester, find.byTooltip('More terminal keys'));
      final f12 = find.byKey(const ValueKey('shortcut-palette-f12'));
      final paletteScroll = find
          .descendant(
            of: find.byType(BottomSheet),
            matching: find.byType(Scrollable),
          )
          .first;
      await tester.scrollUntilVisible(f12, 140, scrollable: paletteScroll);
      await tester.pumpAndSettle();
      await _tap(tester, f12);
      await _tap(tester, find.text('Send F12'));
      expect(client.writes.last, [0x1b, 0x5b, 0x32, 0x34, 0x7e]);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'uncertain composer send preserves draft and requires explicit retry',
    (tester) async {
      final client = _PendingClient()
        ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal')];
      await _mount(tester, client);
      await tester.enterText(_field, 'echo hello');
      client.ack = Completer<void>();
      await tester.tap(find.byTooltip('Send'));
      await tester.pump();
      expect(find.byTooltip('Sending'), findsOneWidget);
      expect(tester.widget<TextField>(_field).controller!.text, 'echo hello');
      expect(client.writes, [utf8.encode('echo hello')]);
      client.ack!.completeError(TimeoutException('lost acknowledgement'));
      await tester.pumpAndSettle();
      expect(find.text('Send not confirmed · review terminal'), findsOneWidget);
      expect(tester.widget<TextField>(_field).controller!.text, 'echo hello');
      expect(client.writes, hasLength(1));
      await _tap(tester, find.byTooltip('Send'));
      expect(find.text('Previous send not confirmed'), findsOneWidget);
      await _tap(tester, find.text('Cancel'));
      expect(client.writes, hasLength(1));
      await _tap(tester, find.byTooltip('Send'));
      client.ack = null;
      await _tap(tester, find.text('Send again'));
      expect(client.writes, hasLength(2));
      expect(tester.widget<TextField>(_field).controller!.text, isEmpty);
      expect(find.text('Send not confirmed · review terminal'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'confirmed draft is cleared even if user switches tabs during send',
    (tester) async {
      final client = _PendingClient()
        ..tabs = [
          fakeTab(id: 'tab-1', title: 'First'),
          fakeTab(id: 'tab-2', title: 'Second'),
        ];
      await _mount(tester, client, tabs: true);
      await tester.enterText(_field, 'first draft');
      client.ack = Completer<void>();
      await tester.tap(find.byTooltip('Send'));
      await tester.pump();
      expect(find.byTooltip('Sending'), findsOneWidget);
      FocusManager.instance.primaryFocus?.unfocus();
      await tester.tap(find.text('Second'));
      await tester.pump(const Duration(milliseconds: 500));
      await tester.pump(const Duration(milliseconds: 500));
      expect(
        tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
        'tab-2',
      );
      await tester.enterText(_field, 'second draft');
      client.ack!.complete();
      await tester.pumpAndSettle();
      expect(tester.widget<TextField>(_field).controller!.text, 'second draft');
      await _tap(tester, find.text('First'));
      expect(tester.widget<TextField>(_field).controller!.text, isEmpty);
      expect(client.writes, [utf8.encode('first draft')]);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'desktop reclaim disables send and shortcut without losing draft',
    (tester) async {
      final client = FakeTerminalClient()
        ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal')];
      await _mount(tester, client);
      await tester.enterText(_field, 'unsent');
      await _tap(tester, find.byTooltip('More terminal keys'));
      await _tap(tester, find.byKey(const ValueKey('shortcut-palette-tab')));
      client.emitDriverChanged('session-tab-1', 'desktop');
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Send Tab'));
      expect(client.writes, isEmpty);
      expect(find.text('Terminal unavailable'), findsOneWidget);
      expect(tester.widget<TextField>(_field).controller!.text, 'unsent');
      expect(
        tester
            .widget<IconButton>(
              find.byWidgetPredicate(
                (w) => w is IconButton && w.tooltip == 'Send',
              ),
            )
            .onPressed,
        isNull,
      );
      expect(
        tester
            .widget<IconButton>(
              find.byWidgetPredicate(
                (w) => w is IconButton && w.tooltip == 'More terminal keys',
              ),
            )
            .onPressed,
        isNull,
      );
      expect(tester.takeException(), isNull);
    },
  );

  test('compose not-attached failure never replays prompt to a recovered attachment', () async {
    final client = FakeTerminalClient()
      ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal')];
    final container = ProviderContainer(
      overrides: [
        terminalClientProvider('host-1').overrideWith((_) async => client),
        workspaceClientProvider('host-1').overrideWith((_) async => client),
      ],
    );
    addTearDown(container.dispose);
    addTearDown(client.dispose);
    final provider = terminalSessionControllerProvider('host-1', 'tab-1');
    final subscription = container.listen(provider, (_, _) {});
    addTearDown(subscription.close);
    await container.read(provider.future);
    final notifier = container.read(provider.notifier);
    client.writeErrors.add(
      StateError('Terminal session is not attached: session-tab-1'),
    );
    await expectLater(
      notifier.sendComposedText('test', withEnter: true),
      throwsStateError,
    );
    expect(client.attachments, hasLength(1));
    expect(
      client.calls.where((call) => call.startsWith('write session-tab-1')),
      hasLength(1),
    );
    expect(client.writes, isEmpty);
  });
}
