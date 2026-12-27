import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/management_bots.dart';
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
  const refreshEvery = Duration(seconds: 4);
  final access = managementAccessProvider(runtimeId);
  // What was read goes together with the access.
  ref.watch(access.select((scope) => scope.access == null));
  final controller = ManagementBotsController(
    ref.watch(access.notifier).client,
    hostChoosesAgent: true,
  );
  void refresh() {
    if (!ref.mounted || !ref.read(access).connected) return;
    unawaited(controller.loaded ? controller.refresh() : controller.load());
  }

  final timer = Timer.periodic(refreshEvery, (_) {
    // Nobody can see the list of a hidden page.
    if (WidgetsBinding.instance.lifecycleState != .hidden) refresh();
  });
  ref
    // Loads as soon as the Host agrees instead of at the next tick.
    ..listen(access.select((scope) => scope.connected), (_, connected) {
      if (connected) refresh();
    })
    ..onDispose(() {
      timer.cancel();
      controller.dispose();
    });
  unawaited(Future.microtask(refresh));
  return controller;
}

/// The chats open above the workspace. [active] is the one shown last.
typedef OpenChatTabs = ({List<String> ids, String? active});

/// Closing a chat only closes the view: the conversation, its Agent and the
/// draft stay.
@Riverpod(keepAlive: true)
class OpenChats extends _$OpenChats {
  /// Stands for the group chat among the ids of Bot chats.
  static const roomId = 'room';

  @override
  OpenChatTabs build(String runtimeId) {
    ref.watch(webAccountControllerProvider);
    return (ids: const [], active: null);
  }

  void open(String id) {
    state = (
      ids: state.ids.contains(id) ? state.ids : [...state.ids, id],
      active: id,
    );
    ref.read(currentWorkbenchViewProvider.notifier).show(.chats);
  }

  void close(String id) {
    final index = state.ids.indexOf(id);
    if (index < 0) return;
    final ids = [...state.ids]..removeAt(index);
    state = (
      ids: ids,
      active: state.active != id
          ? state.active
          : ids.isEmpty
          ? null
          : ids[index.clamp(0, ids.length - 1)],
    );
    if (ids.isEmpty && ref.read(currentWorkbenchViewProvider) == .chats) {
      ref.read(currentWorkbenchViewProvider.notifier).show(.workspace);
    }
  }
}

/// The chat on screen, or null when another page is.
@riverpod
String? shownChat(Ref ref, String runtimeId) =>
    ref.watch(currentWorkbenchViewProvider) == .chats
    ? ref.watch(openChatsProvider(runtimeId)).active
    : null;

extension BotOfChat on ManagementBotsController {
  ManagementBot? botOf(String? chat) =>
      bots.where((bot) => bot.sessionIds.contains(chat)).firstOrNull;
}
