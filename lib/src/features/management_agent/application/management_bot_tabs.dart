import 'dart:async';

import 'package:alera/src/features/management_agent/application/management_bot_tabs_store.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera_management/alera_management.dart';
import 'package:logging/logging.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'management_bot_tabs.g.dart';

final class ManagementBotTabsState {
  const ManagementBotTabsState({
    this.tabs = const [],
    this.activeId,
    this.visible = false,
    this.focusRequest,
    this.pageChat,
    this.roomRequest,
  });

  final List<ManagementBotTab> tabs;
  final String? activeId;

  /// Whether the active chat covers the Workspace.
  final bool visible;

  /// A new object each time a person asks to write in the active chat.
  final Object? focusRequest;

  /// The conversation on the page of the group chat, or null for the group
  /// chat itself.
  final String? pageChat;

  /// A new object each time the page has to show the group chat.
  final Object? roomRequest;

  /// Conversations with a composer in the main work area.
  Set<String> get shown => {
    for (final tab in tabs) tab.sessionId,
    if (visible && activeId == ManagementBotTab.roomId) ?pageChat,
  };

  bool contains(String? id) => tabs.any((tab) => tab.sessionId == id);
}

@Riverpod(keepAlive: true)
ManagementBotTabsRepository managementBotTabsRepository(Ref ref) =>
    ManagementBotTabsStore.localHost();

/// Bot chats opened in the main work area of this window. Closing a tab only
/// closes the view: the conversation, its Agent and the draft are untouched.
@Riverpod(keepAlive: true)
class ManagementBotTabs extends _$ManagementBotTabs {
  /// Shared by the tabs and the dock, so a draft follows its conversation.
  /// Another Host never sees the drafts or cached approvals of this one.
  ManagementSessionMemory memory = ManagementSessionMemory();

  /// What the page of the group chat shows is its own.
  ManagementSessionMemory pageMemory = ManagementSessionMemory();
  Future<void> _saving = Future.value();
  var _epoch = 0;

  @override
  ManagementBotTabsState build() {
    ref.watch(runtimeHostClientProvider);
    memory = ManagementSessionMemory();
    pageMemory = ManagementSessionMemory.beside(memory)..selectedRoom = '';
    unawaited(_restore(++_epoch));
    return const ManagementBotTabsState();
  }

  Future<void> _restore(int epoch) async {
    // The first await also lets build finish before the state is touched.
    await Future<void>.value();
    try {
      final saved = await ref.read(managementBotTabsRepositoryProvider).load();
      if (!ref.mounted || epoch != _epoch || saved.tabs.isEmpty) return;
      // Reopened tabs wait in the strip: starting Alera must not cover the
      // Workspace or move the keyboard away from a Terminal.
      state = ManagementBotTabsState(
        tabs: [
          ...saved.tabs.where((tab) => !state.contains(tab.sessionId)),
          ...state.tabs,
        ],
        activeId: state.activeId ?? saved.activeId,
        visible: state.visible,
        focusRequest: state.focusRequest,
        pageChat: state.pageChat,
        roomRequest: state.roomRequest,
      );
    } catch (error) {
      _log.warning('Bot tabs were not restored: ${error.runtimeType}');
    }
  }

  /// Shows [id], reusing its tab when there is one.
  void open(String id, {String label = ''}) {
    final known = state.contains(id);
    if (!known && state.tabs.length >= ManagementBotTabsStore.maxTabs) return;
    _set(
      tabs: known
          ? [
              for (final tab in state.tabs)
                tab.sessionId == id && label.isNotEmpty
                    ? ManagementBotTab(id, label)
                    : tab,
            ]
          : [...state.tabs, ManagementBotTab(id, label)],
      activeId: id,
      visible: true,
      focusRequest: Object(),
    );
  }

  /// The page shows the group chat again, with [project] or all of them.
  void showRoom(String project) {
    pageMemory
      ..selectedId = null
      ..selectedRoom = project;
    state = _with(pageChat: null, roomRequest: Object());
  }

  void pageShows(String? chat) {
    if (chat != state.pageChat) {
      state = _with(pageChat: chat, roomRequest: state.roomRequest);
    }
  }

  ManagementBotTabsState _with({
    required String? pageChat,
    required Object? roomRequest,
  }) => ManagementBotTabsState(
    tabs: state.tabs,
    activeId: state.activeId,
    visible: state.visible,
    focusRequest: state.focusRequest,
    pageChat: pageChat,
    roomRequest: roomRequest,
  );

  /// Keeps the tabs and returns to the Workspace.
  void showWorkspace() {
    if (!state.visible) return;
    state = ManagementBotTabsState(
      tabs: state.tabs,
      activeId: state.activeId,
      pageChat: state.pageChat,
      roomRequest: state.roomRequest,
    );
  }

  void cycle(int step) {
    final index = state.tabs.indexWhere(
      (tab) => tab.sessionId == state.activeId,
    );
    if (index < 0) return;
    open(state.tabs[(index + step) % state.tabs.length].sessionId);
  }

  void close(String id) => closeAll([id]);

  void closeAll(Iterable<String> ids) {
    final closed = ids.toSet();
    final index = state.tabs.indexWhere(
      (tab) => tab.sessionId == state.activeId,
    );
    final tabs = [
      for (final tab in state.tabs)
        if (!closed.contains(tab.sessionId)) tab,
    ];
    if (tabs.length == state.tabs.length) return;
    final kept = !closed.contains(state.activeId);
    final next = kept
        ? state.activeId
        : tabs.isEmpty
        ? null
        : tabs[index.clamp(0, tabs.length - 1)].sessionId;
    _set(
      tabs: tabs,
      activeId: next,
      visible: state.visible && tabs.isNotEmpty,
      focusRequest: state.focusRequest,
    );
  }

  /// Follows renamed Bots and chats.
  void rename(Map<String, String> labels) {
    if (!state.tabs.any(
      (tab) => (labels[tab.sessionId] ?? tab.label) != tab.label,
    )) {
      return;
    }
    _set(
      tabs: [
        for (final tab in state.tabs)
          ManagementBotTab(tab.sessionId, labels[tab.sessionId] ?? tab.label),
      ],
      activeId: state.activeId,
      visible: state.visible,
      focusRequest: state.focusRequest,
    );
  }

  void _set({
    required List<ManagementBotTab> tabs,
    required String? activeId,
    required bool visible,
    required Object? focusRequest,
  }) {
    state = ManagementBotTabsState(
      tabs: List.unmodifiable(tabs),
      activeId: activeId,
      visible: visible,
      focusRequest: focusRequest,
      pageChat: state.pageChat,
      roomRequest: state.roomRequest,
    );
    final store = ref.read(managementBotTabsRepositoryProvider);
    final record = (tabs: state.tabs, activeId: activeId);
    _saving = _saving.then((_) async {
      try {
        await store.save(record);
      } catch (error) {
        _log.warning('Bot tabs were not saved: ${error.runtimeType}');
      }
    });
  }

  static final _log = Logger('AleraBotTabs');
}
