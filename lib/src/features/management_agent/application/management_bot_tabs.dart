import 'dart:async';

import 'package:alera/src/features/management_agent/application/management_bot_tabs_store.dart';
import 'package:alera/src/features/management_agent/application/management_dock_choice_store.dart';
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
    this.roomRequest,
  });

  /// The chat of the work area, or none. The list beside it leads to the
  /// others, so there is only one.
  final List<ManagementBotTab> tabs;
  final String? activeId;

  /// Whether the active chat covers the Workspace.
  final bool visible;

  /// A new object each time a person asks to write in the active chat.
  final Object? focusRequest;

  /// A new object each time the page has to show another part of the group
  /// chat.
  final Object? roomRequest;

  /// Conversations with a composer in the main work area. Behind the
  /// Workspace there is none, so the dock may show that chat itself.
  Set<String> get shown => {
    if (visible)
      for (final tab in tabs) tab.sessionId,
  };

  bool contains(String? id) => tabs.any((tab) => tab.sessionId == id);
}

@Riverpod(keepAlive: true)
ManagementBotTabsRepository managementBotTabsRepository(Ref ref) =>
    ManagementBotTabsStore.localHost();

@Riverpod(keepAlive: true)
ManagementDockChoiceRepository managementDockChoiceRepository(Ref ref) =>
    ManagementDockChoiceStore.localHost();

/// The chat in the main work area of this window. Closing its tab only closes
/// the view: the conversation, its Agent and the draft are untouched.
@Riverpod(keepAlive: true)
class ManagementBotTabs extends _$ManagementBotTabs {
  /// Shared by the page and the dock, so a draft follows its conversation.
  /// Another Host never sees the drafts or cached approvals of this one. What
  /// is selected in it is what the dock shows.
  ManagementSessionMemory memory = ManagementSessionMemory();

  /// What the page of the group chat shows is its own.
  ManagementSessionMemory pageMemory = ManagementSessionMemory();
  Future<void> _saving = Future.value();
  bool _chosenInDock = false;
  var _epoch = 0;

  @override
  ManagementBotTabsState build() {
    ref.watch(runtimeHostClientProvider);
    memory = ManagementSessionMemory()..selectedRoom = '';
    _chosenInDock = false;
    pageMemory = ManagementSessionMemory.beside(memory)..selectedRoom = '';
    unawaited(_restore(++_epoch));
    unawaited(_restoreDock(_epoch));
    return const ManagementBotTabsState();
  }

  Future<void> _restore(int epoch) async {
    // The first await also lets build finish before the state is touched.
    await Future<void>.value();
    try {
      final saved = await ref.read(managementBotTabsRepositoryProvider).load();
      if (!ref.mounted || epoch != _epoch || state.tabs.isNotEmpty) return;
      // An earlier version kept one tab for each chat.
      final last = saved.tabs
          .where((tab) => tab.sessionId == saved.activeId)
          .firstOrNull;
      if (last == null) return;
      // It waits in the strip: starting Alera must not cover the Workspace or
      // move the keyboard away from a Terminal.
      state = ManagementBotTabsState(tabs: [last], activeId: last.sessionId);
    } catch (error) {
      _log.warning('Bot tabs were not restored: ${error.runtimeType}');
    }
  }

  Future<void> _restoreDock(int epoch) async {
    try {
      final id = await ref.read(managementDockChoiceRepositoryProvider).load();
      if (id == null || !ref.mounted || epoch != _epoch || _chosenInDock) {
        return;
      }
      memory
        ..selectedId = id
        ..selectedRoom = null;
    } catch (error) {
      _log.warning('The dock was not restored: ${error.runtimeType}');
    }
  }

  /// Opens in the dock from now on. Null is the group chat.
  void chooseInDock(String? id) {
    _chosenInDock = true;
    final store = ref.read(managementDockChoiceRepositoryProvider);
    _saving = _saving.then((_) async {
      try {
        await store.save(id);
      } catch (error) {
        _log.warning('The dock was not saved: ${error.runtimeType}');
      }
    });
  }

  /// Shows [id] in place of the chat that was there.
  void open(String id, {String label = ''}) {
    _set(
      tabs: [
        label.isEmpty && state.contains(id)
            ? state.tabs.first
            : ManagementBotTab(id, label),
      ],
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
    state = ManagementBotTabsState(
      tabs: state.tabs,
      activeId: state.activeId,
      visible: state.visible,
      focusRequest: state.focusRequest,
      roomRequest: Object(),
    );
  }

  /// Keeps the tab and returns to the Workspace.
  void showWorkspace() {
    if (!state.visible) return;
    state = ManagementBotTabsState(
      tabs: state.tabs,
      activeId: state.activeId,
      roomRequest: state.roomRequest,
    );
  }

  void close(String id) => closeAll([id]);

  void closeAll(Iterable<String> ids) {
    if (!ids.any(state.contains)) return;
    _set(
      tabs: const [],
      activeId: null,
      visible: false,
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
