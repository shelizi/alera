import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/management_bots.dart';
import 'package:alera_web/src/app/page_state.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/management/application/management_access.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'open_chats.g.dart';

/// The Bots of a Host, read again while something shows them. Without access
/// there is nothing in it.
@riverpod
Raw<ManagementBotsController> managementBots(Ref ref, String runtimeId) {
  final access = managementAccessProvider(runtimeId);
  // What was read goes together with the access.
  ref.watch(access.select((scope) => scope.access == null));
  final controller = ManagementBotsController(
    ref.watch(access.notifier).client,
    hostChoosesAgent: true,
    changes: ref.watch(access.notifier).botChanges,
  );
  void refresh() {
    if (!ref.mounted || !ref.read(access).connected) return;
    unawaited(controller.sync());
  }

  // Nobody can see the list of a hidden page.
  controller.shown = WidgetsBinding.instance.lifecycleState != .hidden;
  final lifecycle = AppLifecycleListener(
    onHide: () => controller.shown = false,
    onShow: () {
      controller.shown = true;
      refresh();
    },
  );
  final timer = Timer.periodic(ManagementBotsController.pollEvery, (_) {
    if (controller.shown && ref.mounted && ref.read(access).connected) {
      unawaited(controller.poll());
    }
  });
  ref
    // Loads as soon as the Host agrees instead of at the next tick.
    ..listen(access.select((scope) => scope.connected), (_, connected) {
      if (connected) refresh();
    })
    ..onDispose(() {
      timer.cancel();
      lifecycle.dispose();
      controller.dispose();
    });
  unawaited(Future.microtask(refresh));
  return controller;
}

/// What the pinned chat tab holds: one chat at a time and the files that were
/// opened from its messages.
class const OpenChatTabs({
  /// The group chat or the chat of a Bot.
  final String chat = OpenChats.roomId,

  /// Every chat shown since the page was opened, whose drafts a reload keeps.
  final List<String> visited = const [],
  final List<ManagementOpenFile> files = const [],

  /// Null while the chat itself is shown.
  final String? fileId,
}) {
  OpenChatTabs copyWith({
    String? chat,
    List<String>? visited,
    List<ManagementOpenFile>? files,
    String? Function()? fileId,
  }) => OpenChatTabs(
    chat: chat ?? this.chat,
    visited: visited ?? this.visited,
    files: files ?? this.files,
    fileId: fileId == null ? this.fileId : fileId(),
  );
}

/// The pinned chat tab of a Host. Leaving it only leaves the view: the
/// conversation, its Agent and the draft stay. A reload comes back to the chat,
/// but not to the files, which may be private.
@Riverpod(keepAlive: true)
class OpenChats extends _$OpenChats {
  /// Stands for the group chat among the ids of Bot chats.
  static const roomId = 'room';

  @override
  OpenChatTabs build(String runtimeId) {
    ref.watch(webAccountControllerProvider);
    final store = ref.watch(pageStateStoreProvider);
    final key = 'chats/$runtimeId';
    listenSelf(
      (_, tabs) => store.write(
        key,
        tabs.visited.isEmpty
            ? null
            : {'ids': tabs.visited, 'active': tabs.chat},
      ),
    );
    return store.restore(key, (saved) {
          final tabs = saved as Map<String, Object?>;
          return OpenChatTabs(
            visited: [...(tabs['ids']! as List).cast<String>()],
            chat: tabs['active'] as String? ?? roomId,
          );
        }) ??
        const OpenChatTabs();
  }

  void _show() => ref.read(currentWorkbenchViewProvider.notifier).show(.chats);

  void open(String id) {
    state = state.copyWith(
      chat: id,
      visited: state.visited.contains(id)
          ? state.visited
          : [...state.visited, id],
      fileId: () => null,
    );
    _show();
  }

  /// The chat that was shown last.
  void showChat() => open(state.chat);

  /// Opens the group chat, or leaves it when it is on screen already.
  void toggleRoom() {
    final shown =
        ref.read(currentWorkbenchViewProvider) == .chats &&
        state.chat == roomId &&
        state.fileId == null;
    shown ? leave() : open(roomId);
  }

  void leave() =>
      ref.read(currentWorkbenchViewProvider.notifier).show(.workspace);

  void openFile(ManagementOpenFile file) {
    state = state.copyWith(
      files: state.files.any((open) => open.id == file.id)
          ? state.files
          : [...state.files, file],
      fileId: () => file.id,
    );
    _show();
  }

  void showFile(String id) {
    state = state.copyWith(fileId: () => id);
    _show();
  }

  /// Shows the file beside it, or the chat after the last one.
  void closeFile(String id) {
    final index = state.files.indexWhere((file) => file.id == id);
    if (index < 0) return;
    final files = [...state.files]..removeAt(index);
    state = state.copyWith(
      files: files,
      fileId: state.fileId != id
          ? null
          : () => files.isEmpty
                ? null
                : files[index.clamp(0, files.length - 1)].id,
    );
  }

  /// They may be private, so they go together with the access.
  void closeFiles() {
    if (state.files.isEmpty) return;
    state = state.copyWith(files: const [], fileId: () => null);
  }

  /// A chat that is gone gives way to the group chat.
  void forget(String id) => state = state.copyWith(
    chat: state.chat == id ? roomId : null,
    visited: [
      for (final other in state.visited)
        if (other != id) other,
    ],
  );
}

/// The chat on screen, or null when another page or a file is.
@riverpod
String? shownChat(Ref ref, String runtimeId) {
  if (ref.watch(currentWorkbenchViewProvider) != .chats) return null;
  final tabs = ref.watch(openChatsProvider(runtimeId));
  return tabs.fileId == null ? tabs.chat : null;
}

/// Lets a reload bring back what was written and not sent in the open chats.
void keepMessagesForReload(ProviderContainer container, String runtimeId) {
  final drafts = managementDraftsProvider(runtimeId);
  if (!container.exists(drafts)) return;
  container
      .read(pageStateStoreProvider)
      .write(
        'messages/$runtimeId',
        container
            .read(drafts)
            .textsOf(container.read(openChatsProvider(runtimeId)).visited),
      );
}

extension BotOfChat on ManagementBotsController {
  ManagementBot? botOf(String? chat) =>
      bots.where((bot) => bot.sessionIds.contains(chat)).firstOrNull;
}
