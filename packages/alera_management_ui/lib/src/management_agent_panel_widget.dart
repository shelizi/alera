part of '../alera_management_ui.dart';

/// The buttons of a panel that can have a window of its own.
class ManagementPanelWindow {
  const ManagementPanelWindow({
    required this.floating,
    required this.onMove,
    this.keepsOnTop = false,
    this.onKeepOnTop,
  });

  /// Whether it is in its own window now.
  final bool floating;
  final VoidCallback onMove;
  final bool keepsOnTop;
  final ValueChanged<bool>? onKeepOnTop;
}

class ManagementAgentPanel extends StatefulWidget {
  const ManagementAgentPanel({
    super.key,
    required this.client,
    required this.memory,
    required this.onClose,
    this.expanded = false,
    this.onToggleSize,
    this.mobileAccess,
    this.touch,
    this.leading,
    this.trailing,
    this.openPlace,
    this.connected = true,
    this.disconnectedMessage = 'Disconnected · cached history only',
    this.active = true,
    this.navigationTarget,
    this.onlySessionId,
    this.page = false,
    this.attention,
    this.groupRequest,
    this.onChoose,
    this.sessionsElsewhere = const {},
    this.onShowElsewhere,
    this.roomElsewhere = false,
    this.onChosen,
    this.composerBuilder,
    this.platform = const ManagementChatPlatform(),
    this.takesKeyboard = false,
    this.window,
  });
  final ManagementAgentClient client;
  final ManagementSessionMemory memory;
  final VoidCallback onClose;
  final bool expanded;
  final VoidCallback? onToggleSize;

  /// Null for the authenticated desktop surface. Remote policy never exposes adapter paths.
  final ManagementJson? mobileAccess;

  /// Whether it is used with a finger and a keyboard on the screen. Null takes
  /// that from [mobileAccess]; a browser on a computer has a remote policy but
  /// a mouse and a keyboard.
  final bool? touch;

  /// Buttons of the app at both ends of the first row, where a phone has no
  /// room for a row of its own above the panel.
  final Widget? leading;
  final Widget? trailing;

  /// What is open in the app, usually a [ManagementOpenPlace]. Null where the
  /// app shows that already.
  final Widget? openPlace;
  final bool connected;

  /// Explains why nothing can be sent while [connected] is false.
  final String disconnectedMessage;
  final bool active;
  final ({Object request, String id})? navigationTarget;

  /// Shows exactly this conversation as a plain page: it never changes to
  /// another one, and a missing one is explained instead of replaced.
  final String? onlySessionId;

  /// Fills a page, so it neither floats nor can be collapsed.
  final bool page;

  /// What waits in the conversations, shown at the list of them. What is on
  /// screen counts as seen.
  final ManagementAttention? attention;

  /// Another one leads back to the group chat, whatever is shown.
  final Object? groupRequest;

  /// Opens another conversation, or the group chat for null, in place of this
  /// panel. With it, a page of one conversation has the list of all of them.
  final void Function(String? id, String title)? onChoose;

  /// Conversations another panel already shows. They are handed to
  /// [onShowElsewhere], so a conversation never has two composers.
  final Set<String> sessionsElsewhere;
  final ValueChanged<String>? onShowElsewhere;

  /// Another panel shows the group chat, so this one opens with a conversation.
  final bool roomElsewhere;

  /// Told what a person chose, null for the group chat, so that it opens again
  /// next time. A conversation that is gone gives way to the group chat then.
  final ValueChanged<String?>? onChosen;
  final ManagementComposerBuilder? composerBuilder;
  final ManagementChatPlatform platform;

  /// Whether the composer has the keyboard from the start.
  final bool takesKeyboard;

  /// Null where the panel cannot have a window of its own.
  final ManagementPanelWindow? window;
  @override
  State<ManagementAgentPanel> createState() => _ManagementAgentPanelState();
}
