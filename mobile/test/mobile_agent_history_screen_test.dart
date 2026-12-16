import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_history.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_history_resume_tracker.dart';
import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_history_recovery_screen.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_history_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

class _HistoryClient extends FakeTerminalClient
    implements MobileAgentHistoryClient, MobileAgentHistoryRecoveryClient {
  bool allowed = true;
  bool resumeAllowed = true;
  bool found = false;
  bool failFirst = false;
  bool extraAccount = false;
  bool wrongPage = false;
  Completer<MobileHistorySearchResult>? delayedSearch;
  final resumeRequests = <MobileHistoryResumeRequest>[];

  @override
  bool get supportsAgentHistoryRecovery => true;

  @override
  Future<List<AgentProfileSummary>> listAgentProfiles() async => const [
    AgentProfileSummary(id: 'codex-profile', name: 'Codex', agentType: 'codex'),
    AgentProfileSummary(
      id: 'claude-profile',
      name: 'Claude',
      agentType: 'claude',
    ),
  ];

  @override
  Future<MobileHistoryLocation> locateAgentHistory(
    MobileHistorySource source,
  ) async => found
      ? MobileHistoryLocation(
          source: source,
          tabId: 'saved-tab',
          sessionId: 'saved-session',
          conversationId: 'activation',
        )
      : MobileHistoryLocation(source: source);

  @override
  Future<MobileHistoryLocation> resumeAgentHistory(
    MobileHistoryResumeRequest request,
  ) async {
    resumeRequests.add(request);
    if (failFirst && resumeRequests.length == 1) {
      throw StateError('lost acknowledgement');
    }
    found = true;
    return locateAgentHistory(request.source);
  }

  final source = MobileHistorySource(
    workspaceId: 'ws',
    projectId: 'p',
    provider: 'codex',
    accountId: 'a' * 64,
    providerSessionId: '550e8400-e29b-41d4-a716-446655440001',
  );

  @override
  bool get supportsAgentHistory => true;

  @override
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot() async =>
      const WorkspaceSidebarSnapshot(
        projects: [ProjectSummary(id: 'p', name: 'Project', repoPath: '/repo')],
        workspaces: [
          WorkspaceSummary(
            id: 'ws',
            projectId: 'p',
            name: 'Main',
            path: '/repo',
          ),
        ],
        tags: [],
        activity: {},
        viewPrefs: MobileViewPrefs(),
        confirmWorkspaceRemoval: true,
      );

  @override
  Future<MobileHistoryAccess> loadHistoryAccess(String? workspaceId) async =>
      MobileHistoryAccess(
        workspaceId: workspaceId,
        deviceId: 'phone',
        enabled: allowed,
        resumeEnabled: resumeAllowed,
        pairedDevice: true,
      );

  @override
  Future<MobileHistorySearchResult> searchAgentHistory({
    String? workspaceId,
    required String text,
    String? provider,
  }) async {
    calls.add('search $workspaceId $text $provider');
    final pending = delayedSearch;
    delayedSearch = null;
    if (pending != null) return pending.future;
    return MobileHistorySearchResult(
      workspaceId: workspaceId,
      items: [
        MobileHistoryHit(
          source: source,
          title: 'Runtime fix',
          goal: 'Repair UI',
        ),
        if (extraAccount)
          MobileHistoryHit(
            source: MobileHistorySource(
              workspaceId: 'ws',
              projectId: 'p',
              provider: 'codex',
              accountId: 'b' * 64,
              providerSessionId: source.providerSessionId,
            ),
            title: 'Another account',
            goal: 'Repair UI in another account',
          ),
      ],
    );
  }

  @override
  Future<MobileHistoryPage> previewAgentHistory(
    MobileHistorySource source, {
    int? before,
  }) async {
    calls.add('preview ${source.providerSessionId} $before');
    return MobileHistoryPage(
      source: wrongPage
          ? MobileHistorySource(
              workspaceId: source.workspaceId,
              projectId: source.projectId,
              provider: source.provider,
              accountId: 'f' * 64,
              providerSessionId: source.providerSessionId,
            )
          : source,
      messages: [
        MobileHistoryMessage(
          role: before == null ? 'assistant' : 'user',
          text: before == null ? 'Latest answer' : 'Earlier question',
        ),
      ],
      nextBefore: before == null ? 100 : null,
    );
  }
}

Future<void> _mountHistory(WidgetTester tester, _HistoryClient client) async {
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
        home: const MobileAgentHistoryScreen(hostId: 'host'),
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

Finder get _searchField =>
    find.widgetWithText(TextField, 'Search indexed session previews');

void main() {
  testWidgets(
    'locale change preserves Agent history query and loaded conversation',
    (tester) async {
      final client = _HistoryClient();
      addTearDown(client.dispose);
      final locale = ValueNotifier<Locale>(const Locale('en'));
      addTearDown(locale.dispose);
      const screen = MobileAgentHistoryScreen(hostId: 'host');
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            workspaceClientProvider('host').overrideWith((_) async => client),
          ],
          child: ValueListenableBuilder<Locale>(
            valueListenable: locale,
            builder: (_, value, _) => MaterialApp(
              locale: value,
              supportedLocales: mobileSupportedLocales,
              localizationsDelegates: GlobalMaterialLocalizations.delegates,
              home: screen,
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.enterText(_searchField, 'repair');
      await _tap(tester, find.text('Search history'));
      expect(find.text('Runtime fix'), findsOneWidget);
      final searchCount = client.calls
          .where((call) => call.startsWith('search '))
          .length;
      await _tap(tester, find.text('Runtime fix'));
      expect(find.text('Latest answer'), findsOneWidget);
      final requestCount = client.calls.length;
      locale.value = const Locale('zh', 'TW');
      await tester.pumpAndSettle();
      expect(find.text('歷史訊息'), findsOneWidget);
      expect(find.text('Latest answer'), findsOneWidget);
      expect(client.calls.length, requestCount);
      locale.value = const Locale('ja', 'JP');
      await tester.pumpAndSettle();
      expect(find.text('履歴メッセージ'), findsOneWidget);
      expect(find.text('Latest answer'), findsOneWidget);
      Navigator.of(tester.element(find.text('履歴メッセージ'))).pop();
      await tester.pumpAndSettle();
      expect(find.text('Runtime fix'), findsOneWidget);
      expect(
        tester.widget<TextField>(find.byType(TextField).first).controller!.text,
        'repair',
      );
      expect(
        client.calls.where((call) => call.startsWith('search ')).length,
        searchCount,
      );
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    },
  );

  testWidgets(
    'paired device can resume and retries identical mutation after lookup',
    (tester) async {
      final client = _HistoryClient()
        ..allowed = true
        ..failFirst = true;
      addTearDown(client.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            workspaceClientProvider('host').overrideWith((ref) async => client),
          ],
          child: MaterialApp(
            home: MobileAgentHistoryRecoveryScreen(
              hostId: 'host',
              source: client.source,
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Resume exact session'), findsOneWidget);
      await tester.tap(find.text('Resume exact session'));
      await tester.pumpAndSettle();
      expect(client.resumeRequests, isEmpty);
      await tester.tap(find.text('Resume'));
      await tester.pumpAndSettle();
      expect(client.resumeRequests, hasLength(1));
      expect(client.resumeRequests.single.profileId, 'codex-profile');
      await tester.tap(find.byTooltip('Locate existing Tab'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Retry same resume'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Retry'));
      await tester.pumpAndSettle();
      expect(client.resumeRequests, hasLength(2));
      expect(
        client.resumeRequests.first.mutationId,
        client.resumeRequests.last.mutationId,
      );
      expect(find.text('Find existing Tab'), findsOneWidget);
      expect(find.text('Resume exact session'), findsNothing);
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pump();
    },
  );

  testWidgets(
    'paired history searches all workspaces and directly opens read-only pages',
    (tester) async {
      final client = _HistoryClient();
      addTearDown(client.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            workspaceClientProvider('host').overrideWith((ref) async => client),
          ],
          child: const MaterialApp(
            home: MobileAgentHistoryScreen(hostId: 'host'),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('All workspaces'), findsOneWidget);
      expect(find.text('Search history'), findsOneWidget);
      await tester.enterText(find.byType(TextField).last, 'repair');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Search history'));
      await tester.pumpAndSettle();
      expect(client.calls, contains('search null repair null'));
      await tester.tap(find.text('Runtime fix'));
      await tester.pumpAndSettle();
      expect(
        client.calls.where((call) => call.startsWith('preview ')),
        hasLength(1),
      );
      expect(find.text('Latest answer'), findsOneWidget);
      await tester.tap(find.text('Load older messages'));
      await tester.pumpAndSettle();
      expect(find.text('Earlier question'), findsOneWidget);
      expect(find.text('Latest answer'), findsOneWidget);
      expect(find.text('Load older messages'), findsNothing);
      expect(
        client.calls.where((call) => call.startsWith('preview ')).length,
        2,
      );
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pump();
    },
  );

  test(
    'resume tracker keys by exact source and Host and retains original profile',
    () {
      final client = _HistoryClient();
      addTearDown(client.dispose);
      final tracker = MobileHistoryResumeTracker();
      final first = tracker.reserve('host', client.source, 'profile-a');
      expect(tracker.reserve('host', client.source, 'profile-b'), same(first));
      expect(tracker.pending('other-host', client.source), isNull);
      final other = tracker.reserve('other-host', client.source, 'profile-a');
      expect(other.mutationId, isNot(first.mutationId));
      tracker.acknowledge('host', other);
      expect(tracker.pending('host', client.source), same(first));
      tracker.acknowledge('host', first);
      expect(tracker.pending('host', client.source), isNull);
    },
  );

  testWidgets(
    'narrow history filters exact source accounts, searches messages and copies only the chosen message',
    (tester) async {
      final client = _HistoryClient()..extraAccount = true;
      await _mountHistory(tester, client);
      final copied = <String>[];
      final messenger = tester.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.setData') {
          copied.add(call.arguments['text'] as String);
        }
        return null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
      );

      tester.view.viewInsets = const FakeViewPadding(bottom: 240);
      await tester.pumpAndSettle();
      await tester.enterText(_searchField, 'repair');
      await _tap(tester, find.text('Search history'));
      tester.view.resetViewInsets();
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      await _tap(tester, find.text('All source accounts'));
      await _tap(tester, find.text('codex · Account aaaaaaaa…aaaa'));
      expect(find.text('1 of 2 matches'), findsOneWidget);
      expect(find.text('Another account'), findsNothing);
      await _tap(tester, find.text('Runtime fix'));
      expect(find.text('Latest answer'), findsOneWidget);
      await _tap(tester, find.byTooltip('Find in messages'));
      tester.view.viewInsets = const FakeViewPadding(bottom: 240);
      await tester.pumpAndSettle();
      await tester.enterText(
        find.widgetWithText(TextField, 'Search loaded messages'),
        'e',
      );
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      tester.view.resetViewInsets();
      await tester.pumpAndSettle();
      expect(find.text('Match 1 / 1'), findsOneWidget);
      await _tap(tester, find.text('Load older messages'));
      expect(find.text('Match 2 / 2'), findsOneWidget);
      expect(find.text('Latest answer'), findsOneWidget);
      await _tap(tester, find.byTooltip('Previous message match'));
      expect(find.text('Earlier question'), findsOneWidget);
      expect(find.text('Latest answer'), findsNothing);
      await _tap(tester, find.byTooltip('Copy message'));
      expect(copied, ['Earlier question']);
      await _tap(tester, find.byTooltip('Next message match'));
      expect(find.text('Latest answer'), findsOneWidget);
      await _tap(tester, find.widgetWithText(ChoiceChip, 'You'));
      expect(find.text('Earlier question'), findsOneWidget);
      expect(
        find.text('Search covers 2 loaded messages only.'),
        findsOneWidget,
      );
      expect(client.resumeRequests, isEmpty);
      expect(client.attachments, isEmpty);
      expect(client.writes, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'late search result cannot replace a new query and wrong page hides its content',
    (tester) async {
      final old = Completer<MobileHistorySearchResult>();
      final client = _HistoryClient()..delayedSearch = old;
      await _mountHistory(tester, client);
      await tester.enterText(_searchField, 'old');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Search history'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 100));
      expect(client.calls, contains('search null old null'));
      await tester.enterText(_searchField, 'new');
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Search history'));
      expect(client.calls, contains('search null new null'));
      old.complete(
        MobileHistorySearchResult(
          items: [
            MobileHistoryHit(source: client.source, title: 'Stale result'),
          ],
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Stale result'), findsNothing);
      client.wrongPage = true;
      await _tap(tester, find.text('Runtime fix'));
      expect(
        find.text(
          'Could not verify the selected native session or authorization.',
        ),
        findsOneWidget,
      );
      expect(find.text('Latest answer'), findsNothing);
      expect(find.byTooltip('Locate or recover session'), findsNothing);
      client.wrongPage = false;
      await _tap(tester, find.byTooltip('Reload messages'));
      expect(find.text('Latest answer'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'unconfirmed resume survives route exit and reentry with the same mutation',
    (tester) async {
      final client = _HistoryClient()..failFirst = true;
      final locale = ValueNotifier<Locale>(const Locale('en'));
      addTearDown(locale.dispose);
      addTearDown(client.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            workspaceClientProvider('host').overrideWith((_) async => client),
          ],
          child: ValueListenableBuilder<Locale>(
            valueListenable: locale,
            builder: (_, value, _) => MaterialApp(
              locale: value,
              supportedLocales: mobileSupportedLocales,
              localizationsDelegates: GlobalMaterialLocalizations.delegates,
              home: Builder(
                builder: (context) => Scaffold(
                  body: Center(
                    child: FilledButton(
                      onPressed: () => Navigator.of(context).push(
                        MaterialPageRoute<void>(
                          builder: (_) => MobileAgentHistoryRecoveryScreen(
                            hostId: 'host',
                            source: client.source,
                          ),
                        ),
                      ),
                      child: const Text('Open recovery'),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Open recovery'));
      await _tap(tester, find.text('Resume exact session'));
      await _tap(tester, find.text('Resume'));
      expect(client.resumeRequests, hasLength(1));
      expect(find.textContaining('Resume not confirmed.'), findsOneWidget);
      locale.value = const Locale('ja', 'JP');
      await tester.pumpAndSettle();
      expect(find.textContaining('再開を確認できません。'), findsOneWidget);
      expect(find.text('同じ再開要求を再試行'), findsNothing);
      expect(client.resumeRequests, hasLength(1));
      locale.value = const Locale('en');
      await tester.pumpAndSettle();
      await tester.pageBack();
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Open recovery'));
      expect(find.text('Retry same resume'), findsOneWidget);
      locale.value = const Locale('ja', 'JP');
      await tester.pumpAndSettle();
      expect(find.text('同じ再開要求を再試行'), findsOneWidget);
      expect(client.resumeRequests, hasLength(1));
      locale.value = const Locale('en');
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Retry same resume'));
      await _tap(tester, find.text('Retry'));
      expect(client.resumeRequests, hasLength(2));
      expect(
        client.resumeRequests.first.mutationId,
        client.resumeRequests.last.mutationId,
      );
      expect(find.text('Find existing Tab'), findsOneWidget);
      expect(client.attachments, isEmpty);
      expect(client.writes, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );
}
