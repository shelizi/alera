import 'dart:typed_data';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/widgets.dart';

import 'management_agent_type_filter.dart';
import 'management_editor_context_card.dart';
import 'management_empty_chat.dart';
import 'management_review_buttons.dart';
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
    this.canonicalAgentId,
    this.agentDisplayName,
    this.agentTypeFilter,
    this.workChanges,
    this.sessionChanges,
    this.roomChanges,
    this.agentChanges,
    this.openRoom,
    this.openRoomMessage,
    this.pairComputers,
    this.openWorker,
    this.openReview,
    this.openLinkedFile,
    this.openWorkspaceFile,
    this.showFile,
    this.openFile,
    this.revealFile,
    this.viewFile,
    this.exportFile,
    this.exportLabel,
    this.runCommand,
    this.roomSearchShortcutLabel,
    this.editorContext,
  });

  /// The editor beside the chat. Null on a device without one.
  final ManagementEditorContextSource? editorContext;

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

  /// Canonicalizes a wire Agent id using the app's descriptor table.
  final String Function(String agentType)? canonicalAgentId;

  /// Display name for a canonical or raw Agent type using the app's descriptors.
  final String Function(String agentType)? agentDisplayName;

  /// Shared multi-select Agent type filter synced with the app's Agents views.
  final AgentTypeFilterController? agentTypeFilter;

  /// Names a Bot whose workers changed, or null when any may have. Without it
  /// a chat does not show workers. Read once, when the chat is built.
  final Stream<String?>? workChanges;

  /// Names a one-on-one conversation that changed, or null when any may have
  /// (such as after reconnecting). Read once, when the panel is built.
  final Stream<String?>? sessionChanges;

  /// Names the project a changed message of the group chat is about, or null
  /// when any may have changed. Without it there is no group chat. Read once,
  /// when the panel is built.
  final Stream<String?>? roomChanges;

  /// Says that an Agent was opened, closed, or does something else. Read once,
  /// like [roomChanges].
  final Stream<Object?>? agentChanges;

  /// Shows the group chat on a page of its own.
  final VoidCallback? openRoom;

  /// Opens the settings that pair other computers. Null on a phone and a
  /// browser, which may not pair.
  final VoidCallback? pairComputers;

  /// Shows a message of the group chat, for a chat that cannot switch to it
  /// itself.
  final ValueChanged<String>? openRoomMessage;

  /// Shows the Terminal of a worker. False when it is gone.
  final Future<bool> Function(ManagementAssignment worker)? openWorker;

  /// Shows the changes or the Git Graph of a worktree beside the chat.
  final ManagementReviewOpener? openReview;

  /// Opens a file that a link names where its worktree is shown, instead of
  /// beside the chat. False leaves it to the chat.
  final bool Function(ManagementLinkedFile file, {int? line})? openLinkedFile;

  /// Opens a file that belongs to a worktree in its own tab there. False when
  /// it belongs to none, or to one that is not open while [stay] is set.
  final Future<bool> Function(String path, {int? line, bool stay})?
  openWorkspaceFile;

  /// Shows any other file in a tab. Without tabs it lies over the window.
  final void Function(ManagementOpenFile file)? showFile;

  /// Opens a file with the program that the computer has for it.
  final Future<bool> Function(String path)? openFile;

  /// Shows a file in the file manager.
  final Future<bool> Function(String path)? revealFile;

  /// A view for a file that is neither a common picture nor text. Null leaves
  /// the file to its own program.
  final Widget? Function(String path)? viewFile;

  /// Offers content that is not on this device to its other apps.
  final Future<void> Function(String name, Uint8List bytes)? exportFile;

  /// What [exportFile] does here, when it is not opening another app.
  final String? exportLabel;

  /// Runs a command where the user sees it and can answer it. Completes when
  /// that Terminal was closed. Null on a device that is not the computer.
  final Future<void> Function(
    BuildContext context,
    String title,
    String command,
  )?
  runCommand;

  /// The effective shortcut for room search, for the search button tooltip.
  final String? roomSearchShortcutLabel;
}

/// A file of a message that is open in a tab.
class ManagementOpenFile {
  const ManagementOpenFile({
    required this.id,
    required this.name,
    required this.view,
    this.icon,
    this.place,
  });
  final String id;
  final String name;
  final Widget view;

  /// Instead of the one that fits [name].
  final IconData? icon;

  /// Where it is, for a tooltip.
  final String? place;
}
