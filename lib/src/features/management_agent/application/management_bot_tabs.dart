import 'dart:async';

import 'package:alera/src/features/management_agent/application/management_bot_tabs_store.dart';
import 'package:alera/src/features/management_agent/application/management_dock_choice_store.dart';
import 'package:alera/src/features/management_agent/application/management_places_store.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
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
    this.files = const [],
    this.fileId,
  });

  /// The chat of the work area, or none. The list beside it leads to the
  /// others, so there is only one.
  final List<ManagementBotTab> tabs;
  final String? activeId;

  /// Whether the chat or a file covers the Workspace.
  final bool visible;

  /// A new object each time a person asks to write in the active chat.
  final Object? focusRequest;

  /// A new object each time the page has to show another part of the group
  /// chat.
  final Object? roomRequest;

  /// Files of messages that belong to no worktree, beside the pinned chat.
  final List<ManagementOpenFile> files;

  /// The one of [files] that is chosen instead of the chat.
  final String? fileId;

  /// The chat that is pinned in the tabs. It starts with the group chat.
  String get chat => activeId ?? ManagementBotTab.roomId;
  bool get showsChat => visible && fileId == null;
  bool get showsFile => visible && fileId != null;

  ManagementBotTabsState copyWith({
    List<ManagementBotTab>? tabs,
    String? Function()? activeId,
    bool? visible,
    Object? focusRequest,
    Object? roomRequest,
    List<ManagementOpenFile>? files,
    String? Function()? fileId,
  }) => ManagementBotTabsState(
    tabs: tabs ?? this.tabs,
    activeId: activeId == null ? this.activeId : activeId(),
    visible: visible ?? this.visible,
    focusRequest: focusRequest ?? this.focusRequest,
    roomRequest: roomRequest ?? this.roomRequest,
    files: files ?? this.files,
    fileId: fileId == null ? this.fileId : fileId(),
  );

  /// Conversations with a composer in the main work area. Behind the
  /// Workspace there is none, so the dock may show that chat itself.
  Set<String> get shown => {if (showsChat) chat};

  bool contains(String? id) => tabs.any((tab) => tab.sessionId == id);
}

/// A file of a message, a tab of the Workspace, or with neither the chat.
typedef _Place = ({String? file, String? workspaceTab});

@Riverpod(keepAlive: true)
ManagementBotTabsRepository managementBotTabsRepository(Ref ref) =>
    ManagementBotTabsStore.localHost();

@Riverpod(keepAlive: true)
ManagementDockChoiceRepository managementDockChoiceRepository(Ref ref) =>
    ManagementDockChoiceStore.localHost();

@Riverpod(keepAlive: true)
ManagementPlaceStore managementPlaceStore(Ref ref) =>
    ManagementPlacesFile.localHost();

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

  /// What was shown, the newest last. Closing a tab leads back along it.
  final _places = <_Place>[];

  void _visit(_Place place) => _places
    ..remove(place)
    ..add(place);

  @override
  ManagementBotTabsState build() {
    ref.watch(runtimeHostClientProvider);
    memory = ManagementSessionMemory()..selectedRoom = '';
    memory.places.keepIn(ref.read(managementPlaceStoreProvider));
    _chosenInDock = false;
    pageMemory = ManagementSessionMemory.beside(memory)..selectedRoom = '';
    _places.clear();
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
      state = state.copyWith(tabs: [last], activeId: () => last.sessionId);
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
    state = state.copyWith(roomRequest: Object());
  }

  /// Shows the pinned tab with the chat that was there.
  void showChat() => _set(
    tabs: state.tabs,
    activeId: state.activeId,
    visible: true,
    focusRequest: Object(),
  );

  /// Shows [file] in a tab of its own beside the chat.
  void openFile(ManagementOpenFile file) {
    _visit((file: file.id, workspaceTab: null));
    state = state.copyWith(
      visible: true,
      fileId: () => file.id,
      files: List.unmodifiable([
        for (final open in state.files) open.id == file.id ? file : open,
        if (state.files.every((open) => open.id != file.id)) file,
      ]),
    );
  }

  void showFile(String id) {
    final file = state.files.where((file) => file.id == id).firstOrNull;
    if (file != null) openFile(file);
  }

  /// Returns to what was shown before it.
  void closeFile(String id) {
    final shown = state.showsFile && state.fileId == id;
    final place = (file: id, workspaceTab: null);
    final before = shown ? _before(place) : null;
    _places.remove(place);
    state = state.copyWith(
      files: List.unmodifiable(state.files.where((file) => file.id != id)),
      fileId: state.fileId == id ? () => null : null,
    );
    if (shown) _return(before);
  }

  /// Keeps the tab and returns to the Workspace, where [tab] is shown.
  void showWorkspace([String? tab]) {
    if (tab != null) _visit((file: null, workspaceTab: tab));
    if (state.visible) state = state.copyWith(visible: false);
  }

  /// The shown [tab] of the Workspace was closed. Whether something else than
  /// the Workspace was shown before it, which is shown again.
  bool returnFrom(String tab) {
    final place = (file: null, workspaceTab: tab);
    // The Workspace is behind this page anyway.
    if (state.visible) {
      _places.remove(place);
      return true;
    }
    final before = _places.contains(place) ? _before(place) : null;
    _places.remove(place);
    if (before == null || before.workspaceTab != null) return false;
    _return(before);
    return true;
  }

  _Place? _before(_Place place) => _places
      .where(
        (known) =>
            known != place &&
            (known.file == null ||
                state.files.any((file) => file.id == known.file)),
      )
      .lastOrNull;

  void _return(_Place? place) {
    if (place == null || place.workspaceTab != null) return showWorkspace();
    if (place.file case final file?) return showFile(file);
    showChat();
  }

  void closeAll(Iterable<String> ids) {
    if (!ids.any(state.contains)) return;
    _set(
      tabs: const [],
      activeId: null,
      visible: state.visible,
      focusRequest: state.focusRequest,
      keepsFile: true,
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
      keepsFile: true,
    );
  }

  void _set({
    required List<ManagementBotTab> tabs,
    required String? activeId,
    required bool visible,
    required Object? focusRequest,
    bool keepsFile = false,
  }) {
    if (visible && !keepsFile) _visit((file: null, workspaceTab: null));
    state = state.copyWith(
      tabs: List.unmodifiable(tabs),
      activeId: () => activeId,
      visible: visible,
      focusRequest: focusRequest,
      fileId: keepsFile ? null : () => null,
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
