part of 'management_room_view.dart';

/// Someone to write to, or a project to write about. A new Agent has the ID of
/// its profile, and one that is not in the chat yet that of its tab.
class _Offer {
  const _Offer({
    required this.target,
    this.starts = false,
    this.project = false,
    this.join,
    this.remote,
    this.closed,
  });
  final ManagementRoomTarget target;
  final bool starts;
  final bool project;
  final ManagementRoomAgent? join;

  /// What it makes of a task for another computer.
  final ManagementRemoteDraft? remote;

  /// Why it cannot be chosen now.
  final String? closed;
}

/// What takes the place of the messages.
enum _Panel { board, search, agents, relations }

/// The group chat: everything that is said and done, or only what is about
/// one project.
class ManagementRoomView extends StatefulWidget {
  const ManagementRoomView({
    super.key,
    required this.controller,
    required this.memory,
    this.request,
    this.canControl = true,
    this.mayWrite,
    this.offline = false,
    this.otherComputers = true,
    this.remoteResults = true,
    this.canDecide = true,
    this.touch = false,
    this.localFiles,
    this.titled = false,
    this.onOpenChat,
    this.openWorker,
    this.openReview,
    this.agentIcon,
    this.canonicalAgentId,
    this.agentDisplayName,
    this.agentTypeFilter,
    this.pickFiles,
    this.pastedFiles,
    this.hasPastedFiles,
    this.composerBuilder,
    this.runCommand,
    this.searchShortcutLabel,
  });
  final ManagementRoomsController controller;

  /// Keeps the unsent text while the view is closed.
  final ManagementSessionMemory memory;

  /// Another one says that someone was led here, maybe to a message that
  /// [memory] knows.
  final Object? request;
  final bool canControl;

  /// Whether this person may write, also while [canControl] is false because
  /// the Host is unreachable. Null where the two are the same.
  final bool? mayWrite;

  /// Says beside the composer why nothing can be sent.
  final bool offline;

  /// Whether work can be given to another computer here, and work of another
  /// one taken over.
  final bool otherComputers;

  /// Whether the files of work on another computer may be asked for.
  final bool remoteResults;

  /// Whether this is the computer. A phone decides only what the Host offers.
  final bool canDecide;
  final bool touch;

  /// Whether the path of an attachment is one of this device. Null: only
  /// without [touch].
  final bool? localFiles;

  /// Whether the header names the group chat.
  final bool titled;

  /// Shows the chat in which a Bot answers.
  final ValueChanged<String>? onOpenChat;
  final Future<bool> Function(ManagementAssignment worker)? openWorker;
  final ManagementReviewOpener? openReview;
  final Widget Function(String provider, double size)? agentIcon;
  final String Function(String agentType)? canonicalAgentId;
  final String Function(String agentType)? agentDisplayName;
  final AgentTypeFilterController? agentTypeFilter;
  final Future<List<ManagementAttachment>> Function()? pickFiles;
  final Future<List<ManagementAttachment>> Function()? pastedFiles;

  /// As in the platform of the chat.
  final Future<bool> Function()? hasPastedFiles;
  final ManagementComposerBuilder? composerBuilder;

  /// As in the platform of the chat.
  final Future<void> Function(
    BuildContext context,
    String title,
    String command,
  )?
  runCommand;
  final String? searchShortcutLabel;

  @override
  State<ManagementRoomView> createState() => _ManagementRoomViewState();
}
