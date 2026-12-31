import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/agent_activity.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/kept_terminals.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/terminal_area.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'sidebar_fixture.dart' as catalog;

const tabsWorkspace = 'main';

WorkspaceTabSummary terminalTab(String id, {bool pinned = false}) => .new(
  id: id,
  workspaceId: tabsWorkspace,
  kind: 'terminal',
  title: id,
  payload: {'terminalSessionId': 'session-$id', if (pinned) 'pinned': true},
  updatedAtRevision: '2026-01-01T00:00:00Z',
);

/// A Host with a few terminals that say their name.
class TabsClient(final List<WorkspaceTabSummary> tabs)
    implements MobileRuntimeClient {
  @override
  bool get supportsPromptFileUpload => false;
  @override
  bool get supportsTabPin => true;
  @override
  bool get supportsTabRename => true;
  @override
  bool get supportsAutomaticTabTitle => true;

  /// The tabs whose name was given up.
  final automatic = <String>[];

  @override
  Future<void> useAutomaticTabTitle(WorkspaceTabSummary tab) async =>
      automatic.add(tab.id);
  @override
  bool get supportsWorkspaceGitFileHistory => true;
  @override
  bool get supportsWorkspaceGitFullContext => false;
  @override
  bool get supportsProjectGitFavorites => false;
  @override
  Stream<MobileRuntimeEvent> get events => const .empty();
  @override
  Stream<MobileTerminalOutputEvent> get terminalOutput => const .empty();

  /// What the Host was asked about the output, in order.
  final pauses = <(String, bool)>[];

  @override
  Future<void> setTerminalOutputPaused(String sessionId, bool paused) async =>
      pauses.add((sessionId, paused));

  /// What was typed into any terminal.
  final written = <String>[];

  @override
  Future<void> writeTerminal(
    String sessionId,
    List<int> bytes, {
    bool bracketedPaste = false,
    bool deferredEnter = false,
  }) async => written.add(String.fromCharCodes(bytes));

  /// Which commits were asked for.
  final scopes = <MobileGitBranchScope>[];

  @override
  Future<MobileWorkspaceGitHistory> loadWorkspaceGitHistoryPage(
    String workspaceId, {
    required MobileGitBranchScope scope,
    MobileGitSelectedBranch? selectedBranch,
    MobileGitHistoryCursor? cursor,
    int limit = 60,
  }) async {
    scopes.add(scope);
    return MobileWorkspaceGitHistory(
      commits: [
        .new(
          id: 'a' * 40,
          parents: const [],
          summary: 'First commit',
          message: 'First commit',
          author: 'Someone',
          timestamp: 1700000000,
        ),
      ],
      refs: const [],
      truncated: false,
      branch: 'main',
    );
  }

  @override
  Future<MobileTerminalSession> createTerminal(
    String workspaceId, {
    String? title,
    int cols = 80,
    int rows = 24,
    bool autoCloseOnSuccess = false,
  }) {
    tabs.add(terminalTab('new'));
    return attachTerminal('new');
  }

  @override
  Future<void> terminateObservedTerminal(WorkspaceTabSummary tab) async {}

  @override
  Future<void> removeObservedTab(WorkspaceTabSummary tab) async =>
      tabs.removeWhere((other) => other.id == tab.id);

  @override
  Future<MobileTerminalSession> attachTerminal(
    String tabId, {
    int? cols,
    int? rows,
  }) async {
    attached.add(tabId);
    return .new(
      tab: terminalTab(tabId),
      attachment: .new(
        sessionId: 'session-$tabId',
        created: false,
        running: true,
        snapshot: 'This is $tabId'.codeUnits,
      ),
    );
  }

  /// The tabs whose terminal was attached, in order.
  final attached = <String>[];

  /// The sizes that were stated, in order.
  final resized = <(int, int)>[];

  @override
  Future<void> resizeTerminal(String sessionId, int cols, int rows) async =>
      resized.add((cols, rows));
  @override
  Future<void> detachTerminal(String sessionId) async =>
      detached.add(sessionId);

  /// The terminals that were let go, in order.
  final detached = <String>[];

  @override
  Object? noSuchMethod(Invocation invocation) =>
      throw UnimplementedError('${invocation.memberName}');
}

class _Transfer implements TerminalTransfer {
  @override
  void Function() receive({
    required bool Function() isCurrent,
    required bool Function() acceptsPaste,
    void Function(String text)? onText,
    required void Function(List<LocalFile> files) onFiles,
    void Function(bool over)? onHover,
  }) => () {};

  @override
  Object? noSuchMethod(Invocation invocation) =>
      throw UnimplementedError('${invocation.memberName}');
}

class _Places implements WorkbenchPlaceStore {
  @override
  String? read() => null;
  @override
  void write(String? place) {}
}

class _Layouts implements WorkbenchLayoutStore {
  @override
  String? read() => null;
  @override
  void write(String? layout) {}
}

/// The tabs of [client] with [agents] in them.
Widget tabsApp(
  TabsClient client, {
  List<AgentPresenceSummary> agents = const [],
  ThemeData? theme,
  bool onScreen = true,
  KeptTerminals? kept,
}) => ProviderScope(
  overrides: [
    workbenchPlaceStoreProvider.overrideWithValue(_Places()),
    workbenchLayoutStoreProvider.overrideWithValue(_Layouts()),
    terminalTransferProvider.overrideWithValue(_Transfer()),
    terminalTabsProvider.overrideWith((_, _) async => [...client.tabs]),
    hostConnectionProvider.overrideWithBuild((_, _) async => client),
    workspaceSyncStateProvider.overrideWith((_, _) async => null),
    agentChoicesProvider.overrideWith((_, _) async => null),
    agentActivityProvider.overrideWithBuild((_, _) async => null),
    hostCatalogProvider.overrideWith(
      (_, _) async => HostCatalog(
        projects: [catalog.project('alera')],
        workspaces: [catalog.workspace(tabsWorkspace, main: true)],
        agents: agents,
      ),
    ),
  ],
  child: MaterialApp(
    theme: theme,
    home: Scaffold(
      body: Consumer(
        builder: (context, ref, _) => TerminalArea(
          client: client,
          runtimeId: catalog.fixtureHost,
          workspaceId: tabsWorkspace,
          onScreen: onScreen,
          kept: kept,
          onOpenDocument: (document) => ref
              .read(workbenchPlaceControllerProvider.notifier)
              .openDocument(tabsWorkspace, document),
        ),
      ),
    ),
  ),
);
