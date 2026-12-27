import 'package:alera_management/alera_management.dart';
import 'package:flutter/widgets.dart';

import 'management_empty_chat.dart';
import 'management_suggestions.dart';

/// What the surrounding app can do for a chat. Anything left out is hidden.
class ManagementChatPlatform {
  const ManagementChatPlatform({
    this.pickFiles,
    this.pastedFiles,
    this.hasPastedFiles,
    this.findFiles,
    this.openChat,
    this.removeChat,
    this.identity,
    this.agentIcon,
    this.workChanges,
    this.roomChanges,
    this.openRoom,
    this.openWorker,
  });

  final Future<List<ManagementAttachment>> Function()? pickFiles;

  /// Files or a picture on the clipboard. Text is pasted as usual.
  final Future<List<ManagementAttachment>> Function()? pastedFiles;

  /// Whether [pastedFiles] would find something, without reading it. Only a
  /// phone needs it, for the menu of the text field.
  final Future<bool> Function()? hasPastedFiles;

  /// Files in the worktree chosen for a chat, best match first. Null when the
  /// chat has none.
  final Future<List<ManagementSuggestion>?> Function(
    String sessionId,
    String query,
  )?
  findFiles;

  /// Shows another chat of the same Bot.
  final void Function(String sessionId, String title)? openChat;

  /// Takes the only chat shown out of its Bot. Null leaves it out of the menu.
  final void Function()? removeChat;

  /// The Bot of the only chat shown.
  final ManagementChatIdentity? identity;

  /// The logo of an Agent.
  final Widget Function(String provider, double size)? agentIcon;

  /// Names a Bot whose workers changed, or null when any may have. Without it
  /// a chat does not show workers. Read once, when the chat is built.
  final Stream<String?>? workChanges;

  /// Names the project a changed message of the group chat is about, or null
  /// when any may have changed. Without it there is no group chat. Read once,
  /// when the panel is built.
  final Stream<String?>? roomChanges;

  /// Shows the group chat on a page of its own.
  final VoidCallback? openRoom;

  /// Shows the Terminal of a worker. False when it is gone.
  final Future<bool> Function(ManagementAssignment worker)? openWorker;
}
