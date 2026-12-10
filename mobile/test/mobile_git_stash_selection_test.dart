import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_stash_selection.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_stash_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

final _first = MobileGitStashItem(oid: 'b' * 40, message: 'Editor fix');
final _second = MobileGitStashItem(oid: 'c' * 40, message: 'Queue fix');
final _third = MobileGitStashItem(oid: 'd' * 40, message: 'Keep this work');

MobileGitStashState _catalog({
  List<MobileGitStashItem>? items,
  bool truncated = false,
  String branch = 'main',
  bool dirty = true,
}) => MobileGitStashState(
  workspaceId: 'ws',
  branch: branch,
  headOid: 'a' * 40,
  trackedChanges: dirty,
  operationInProgress: false,
  items: List.unmodifiable(items ?? [_first, _second, _third]),
  truncated: truncated,
);

class _Client extends FakeTerminalClient
    implements
        MobileWorkspaceGitStashClient,
        MobileWorkspaceGitStashManageClient,
        MobileWorkspaceGitStashPreviewClient {
  MobileGitStashState state = _catalog();
  final drops = <String>[];
  final previews = <String>[];
  bool manage = true;
  bool failSecond = false;
  bool changeAfterFirst = false;
  bool badReceipt = false;
  int loads = 0;

  @override
  bool get supportsWorkspaceGitStash => true;
  @override
  bool get supportsWorkspaceGitStashManage => manage;
  @override
  bool get supportsWorkspaceGitStashPreview => true;
  @override
  Future<MobileGitStashState> loadWorkspaceGitStashes(
    String workspaceId,
  ) async {
    loads++;
    expect(workspaceId, 'ws');
    return state;
  }

  @override
  Future<MobileGitStashState> saveWorkspaceGitStash(
    MobileGitStashState observed,
    String message,
  ) async => throw StateError('Unexpected save');
  @override
  Future<MobileGitStashState> applyWorkspaceGitStash(
    MobileGitStashState observed,
    String oid,
  ) async => throw StateError('Unexpected apply');
  @override
  Future<MobileGitStashPopResult> popWorkspaceGitStash(
    MobileGitStashState observed,
    String oid,
  ) async => throw StateError('Unexpected pop');
  @override
  Future<MobileGitStashState> dropWorkspaceGitStash(
    MobileGitStashState observed,
    String oid,
  ) async {
    expect(observed, same(state));
    drops.add(oid);
    if (failSecond && drops.length == 2) {
      throw TimeoutException('Lost response');
    }
    if (badReceipt) return state;
    final result = _catalog(
      items: state.items.where((item) => item.oid != oid).toList(),
    );
    state = changeAfterFirst && drops.length == 1
        ? _catalog(items: result.items.reversed.toList())
        : result;
    return result;
  }

  @override
  Future<MobileGitStashPreview> previewWorkspaceGitStash(
    String workspaceId,
    String oid,
  ) async {
    previews.add(oid);
    return MobileGitStashPreview(
      workspaceId: workspaceId,
      oid: oid,
      stagedPatch: '',
      unstagedPatch: '',
      stagedTruncated: false,
      unstagedTruncated: false,
    );
  }
}

Future<MobileStashDropReceipt> _drop(
  _Client client,
  MobileGitStashState observed, {
  bool connected = true,
}) => dropReviewedMobileStashes(
  observed: observed,
  selected: [_first, _second],
  client: client,
  manager: client,
  stillCurrent: () => connected,
);

Future<void> _mount(WidgetTester tester, _Client client) async {
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(tester.view.resetViewInsets);
  addTearDown(client.dispose);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        workspaceClientProvider('host').overrideWith((_) async => client),
      ],
      child: MaterialApp(
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(1.25)),
          child: child!,
        ),
        home: const WorkspaceGitStashScreen(hostId: 'host', workspaceId: 'ws'),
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

Finder get _filter =>
    find.widgetWithText(TextField, 'Find stash message or ID');

void main() {
  test('full exact catalog is rechecked before each drop, leaving unselected stash', () async {
    final client = _Client();
    addTearDown(client.dispose);
    final receipt = await _drop(client, client.state);
    expect(receipt.complete, isTrue);
    expect(receipt.confirmed, 2);
    expect(client.drops, [_first.oid, _second.oid]);
    expect(client.loads, 2);
    expect(client.state.items.map((item) => item.oid), [_third.oid]);
    expect(client.state.trackedChanges, isTrue);
  });

  test('truncated, duplicate, missing capability, changed branch and disconnected catalogs are rejected', () async {
    final client = _Client();
    addTearDown(client.dispose);
    expect(canReviewMobileStashBatch(_catalog(truncated: true)), isFalse);
    expect(
      canReviewMobileStashBatch(_catalog(items: [_first, _first])),
      isFalse,
    );
    expect((await _drop(client, _catalog(truncated: true))).confirmed, 0);
    final observed = client.state;
    client.state = _catalog(branch: 'other');
    expect((await _drop(client, observed)).confirmed, 0);
    client.state = observed;
    client.manage = false;
    expect((await _drop(client, observed)).confirmed, 0);
    client.manage = true;
    expect((await _drop(client, observed, connected: false)).confirmed, 0);
    expect(client.drops, isEmpty);
  });

  test('batch stops on changed catalog after confirmed first item', () async {
    final client = _Client()..changeAfterFirst = true;
    addTearDown(client.dispose);
    final receipt = await _drop(client, client.state);
    expect(receipt.confirmed, 1);
    expect(receipt.uncertain, isFalse);
    expect(receipt.complete, isFalse);
    expect(client.drops, [_first.oid]);
  });

  test('lost response and incorrect receipt never retry', () async {
    final client = _Client()..failSecond = true;
    addTearDown(client.dispose);
    final partial = await _drop(client, client.state);
    expect(partial.confirmed, 1);
    expect(partial.uncertain, isTrue);
    expect(client.drops, [_first.oid, _second.oid]);
    final wrong = _Client()..badReceipt = true;
    addTearDown(wrong.dispose);
    final receipt = await _drop(wrong, wrong.state);
    expect(receipt.confirmed, 0);
    expect(receipt.uncertain, isTrue);
    expect(wrong.drops, [_first.oid]);
  });

  testWidgets(
    'mobile search, preview and hidden selection review keep exact unselected stash',
    (tester) async {
      final client = _Client();
      await _mount(tester, client);
      final clipboard = <String>[];
      final messenger = tester.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.setData') {
          clipboard.add(call.arguments['text'] as String);
        }
        return null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
      );
      await _tap(tester, find.byTooltip('Manage stashes'));
      await _tap(tester, find.text('Editor fix'));
      expect(client.previews, [_first.oid]);
      expect(find.text('No staged changes in this stash.'), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      tester.view.viewInsets = const FakeViewPadding(bottom: 240);
      await tester.pumpAndSettle();
      await tester.enterText(_filter, 'fix');
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Select visible'));
      expect(find.text('2 of 3 stashes · 2 selected'), findsOneWidget);
      await tester.enterText(_filter, 'queue');
      await tester.pumpAndSettle();
      expect(find.text('1 selected outside filter'), findsOneWidget);
      expect(tester.takeException(), isNull);
      tester.view.resetViewInsets();
      await tester.pumpAndSettle();
      await _tap(tester, find.byTooltip('Stash details actions'));
      await _tap(tester, find.text('Copy stash ID'));
      expect(clipboard, [_second.oid]);
      await _tap(tester, find.text('Review drop (2)'));
      expect(find.text('Drop selected stashes?'), findsOneWidget);
      expect(find.textContaining('· Editor fix'), findsOneWidget);
      expect(find.textContaining('· Queue fix'), findsOneWidget);
      expect(client.drops, isEmpty);
      await _tap(tester, find.text('Cancel'));
      expect(client.drops, isEmpty);
      await _tap(tester, find.text('Review drop (2)'));
      await _tap(tester, find.text('Drop 2 stashes'));
      expect(client.drops, [_first.oid, _second.oid]);
      expect(find.text('Dropped 2 stashes.'), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(find.text('Keep this work'), findsOneWidget);
      expect(find.text('Editor fix'), findsNothing);
      expect(find.text('Queue fix'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('changed stash list after review aborts before sending a drop', (
    tester,
  ) async {
    final client = _Client();
    await _mount(tester, client);
    await _tap(tester, find.byTooltip('Manage stashes'));
    await tester.enterText(_filter, 'fix');
    await tester.pumpAndSettle();
    await _tap(tester, find.text('Select visible'));
    await _tap(tester, find.text('Review drop (2)'));
    client.state = _catalog(items: [_second, _first, _third]);
    await _tap(tester, find.text('Drop 2 stashes'));
    expect(client.drops, isEmpty);
    expect(find.textContaining('Confirmed 0 of 2.'), findsOneWidget);
    expect(find.text('Refresh the stash list'), findsOneWidget);
    await _tap(tester, find.byTooltip('Refresh stash selection'));
    expect(find.text('2 of 3 stashes · 0 selected'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'truncated catalog permits search and preview without batch drop',
    (tester) async {
      final client = _Client()..state = _catalog(truncated: true);
      await _mount(tester, client);
      await _tap(tester, find.byTooltip('Manage stashes'));
      expect(
        find.textContaining('Batch drop requires a complete list'),
        findsOneWidget,
      );
      expect(find.text('Select visible'), findsNothing);
      expect(find.textContaining('Review drop'), findsNothing);
      await tester.enterText(_filter, _third.oid);
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Keep this work'));
      expect(client.previews, [_third.oid]);
      expect(client.drops, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );
}
