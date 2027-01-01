import 'package:alera_management/alera_management.dart';

import 'management_editor_context_card.dart';
import 'management_remote_draft.dart';
import 'management_remote_hosts.dart';
import 'management_room_offers.dart';
import 'management_rooms_controller.dart';

/// Who the message being written is for and what it is about, without the
/// words and the files.
class ManagementRoomAddress {
  ManagementRoomTarget? target;

  /// More Bots that get the message, each on its own.
  List<ManagementRoomTarget> alsoTo = const [];
  ManagementRoomMessage? replyTo;

  /// The recipient is an Agent that starts with this message.
  bool starts = false;
  String? startIn;
  ManagementWorkerChoice choice = (model: null, effort: null);

  /// The recipient is added to the chat with this message.
  ManagementRoomAgent? join;

  /// Set when the chosen project is on another computer. Then the message
  /// starts an Agent there, and has no other recipient.
  ManagementRemoteDraft? remote;

  /// The project chosen after a `#`.
  String? about;

  /// The worktree dropped on the composer, for an Agent chosen afterwards.
  String? dropped;

  /// The message that a message written again answers. While it is not loaded,
  /// a stand-in keeps its ID and the quoted words.
  static ManagementRoomMessage? answered(
    ManagementRoomsController rooms,
    String? id,
    ({String author, String text})? quote,
    String projectId,
  ) => id == null
      ? null
      : rooms.message(id) ??
            ManagementRoomMessage(
              sequence: 0,
              id: id,
              projectId: projectId,
              author: ManagementRoomAuthor.bot,
              authorName: quote?.author ?? '',
              text: quote?.text ?? '',
            );

  /// Nobody is chosen. [about] and [dropped] stay.
  void clearRecipient() {
    target = null;
    alsoTo = const [];
    replyTo = null;
    starts = false;
    startIn = null;
    choice = (model: null, effort: null);
    join = null;
    remote = null;
  }

  /// Everyone the message is for, when somebody was chosen.
  List<ManagementRoomTarget> get recipients => [?target, ...alsoTo];

  void keep(List<ManagementRoomTarget> kept) {
    target = kept.first;
    alsoTo = kept.sublist(1);
  }

  /// Deleting the last name leaves the message to the lead, also as an answer.
  /// [named] are the tags still written, each with the `@`.
  void tagDeleted(List<String> named, ManagementRoomTarget? lead) {
    final kept = [
      for (final target in recipients)
        if (named.contains('@${target.name}')) target,
    ];
    if (kept.isNotEmpty) return keep(kept);
    final reply = replyTo;
    clearRecipient();
    if (reply == null) return;
    replyTo = reply;
    target = lead;
  }

  /// How many Bots one message can have, as the Host counts them.
  static const maxBots = 10;

  /// Whether [offer] joins the Bots named before instead of taking their
  /// place. [named] is whether they count as named.
  bool joins(
    ManagementRoomOffer offer,
    ManagementRoomsController rooms, {
    required bool named,
  }) =>
      rooms.offers('severalBots') &&
      !offer.project &&
      !offer.starts &&
      offer.join == null &&
      offer.target.bot &&
      !starts &&
      join == null &&
      target?.bot == true &&
      named;

  /// Makes [offer] the recipient, or what the message is about. A new Agent
  /// gets a worktree where only one can be meant.
  void take(ManagementRoomOffer offer, ManagementRoomsController rooms) {
    if (offer.remote case final elsewhere?) {
      clearRecipient();
      about = null;
      dropped = null;
      remote = elsewhere;
      return;
    }
    if (offer.project) {
      if (remote != null) choice = (model: null, effort: null);
      remote = null;
      about = offer.target.id;
      dropped = null;
    } else {
      clearRecipient();
      target = offer.target;
      starts = offer.starts;
      join = offer.join;
      if (!starts && !offer.target.bot) about = null;
    }
    final chosen = startWorktree(rooms)?.projectId;
    if (starts && (chosen == null || chosen != about)) {
      final project = about ?? rooms.project;
      final free = [
        for (final worktree in rooms.startWorktrees)
          if (!worktree.busy &&
              (project == '' || worktree.projectId == project))
            worktree.id,
      ];
      // More than one is a decision, unless it was made before.
      startIn = about != null && free.contains(dropped)
          ? dropped
          : free.contains(rooms.worktree)
          ? rooms.worktree
          : free.singleOrNull;
    }
  }

  /// Takes out whoever [rooms] does not have. Null when everyone is still
  /// there, and else whether nobody was kept.
  bool? leaveOutMissing(ManagementRoomsController rooms) {
    if (about case final chosen?
        when !managementIsRemoteProject(chosen) &&
            rooms.ofProject(chosen) == null) {
      about = null;
    }
    final adds = rooms.offers('followAgents');
    bool there(ManagementRoomTarget target) {
      if (starts) return rooms.agents.any((agent) => agent.id == target.id);
      // A Host that cannot add says so beside the message.
      if (join case final join?) {
        return !adds || rooms.openAgents.of(join.tabId) != null;
      }
      return rooms.targets.any(
        (each) => each.id == target.id && each.bot == target.bot,
      );
    }

    final kept = [
      for (final target in recipients)
        if (there(target)) target,
    ];
    final computerGone =
        remote != null &&
        !rooms.peers.any((peer) => peer.runtimeId == remote!.runtimeId);
    if (!computerGone && kept.length == recipients.length) return null;
    if (computerGone || kept.isEmpty) {
      clearRecipient();
      return true;
    }
    keep(kept);
    return false;
  }

  ManagementRemoteHost? remoteHost(ManagementRoomsController rooms) =>
      switch (remote) {
        final remote? => rooms.remoteHost(remote.runtimeId),
        null => null,
      };

  /// Why nothing can be sent to the other computer now.
  String? remoteProblem(
    ManagementRoomsController rooms, {
    required bool files,
  }) => remote?.problem(remoteHost(rooms), files: files);

  /// Why what was chosen cannot be sent as it is. A Host may stop offering
  /// something, such as after a change to an older one. Nothing is left out
  /// unasked, so this waits for the user.
  String? unsendable(
    ManagementRoomsController rooms, {
    required bool hasFiles,
    required bool takesFiles,
  }) {
    if (!rooms.featuresKnown) return null;
    if (hasFiles && !takesFiles) {
      return 'This Host does not take files now. Remove them to send only the text.';
    }
    if (alsoTo.isNotEmpty && !rooms.offers('severalBots')) {
      return 'This Host sends to one Bot at a time. Keep only one.';
    }
    if (join != null && !rooms.offers('followAgents')) {
      return 'This Host cannot add Agents now. Choose someone else.';
    }
    return null;
  }

  /// Whether it can be sent as chosen, and a new Agent has everything it needs
  /// to start. [known] is whether the Host asked now has the recipients.
  bool canStart(
    ManagementRoomsController rooms, {
    required bool hasFiles,
    required bool takesFiles,
    required bool known,
  }) =>
      unsendable(rooms, hasFiles: hasFiles, takesFiles: takesFiles) == null &&
      // Nobody is written to before the new Host is known to have them.
      (known || target == null && remote == null) &&
      switch (remote) {
        final remote? =>
          remoteProblem(rooms, files: takesFiles && hasFiles) == null &&
              remote.start(remoteHost(rooms)) != null,
        null => !starts || startWorktree(rooms) != null,
      };

  /// What the message will be about.
  String project(ManagementRoomsController rooms) =>
      join?.projectId ??
      rooms.projectOf(
        target: starts ? null : target,
        reply: replyTo,
        startIn: starts ? startIn : null,
        chosen: about,
      );

  /// Where a new Agent can start, those of the chosen project first.
  List<ManagementRoomStartWorktree> worktrees(ManagementRoomsController rooms) {
    final all = rooms.startWorktrees;
    return [
      ...all.where((worktree) => worktree.projectId == about),
      ...all.where((worktree) => worktree.projectId != about),
    ];
  }

  /// Another worker may have taken the chosen worktree in the meantime.
  ManagementRoomStartWorktree? startWorktree(ManagementRoomsController rooms) =>
      rooms.startWorktrees
          .where((worktree) => worktree.id == startIn && !worktree.busy)
          .firstOrNull;

  /// The Agent that starts, when something can be chosen for it.
  ManagementRoomStartAgent? choosable(ManagementRoomsController rooms) =>
      !starts
      ? null
      : rooms.agents
            .where((agent) => agent.id == target?.id)
            .where((agent) => agent.choosesModel || agent.efforts.isNotEmpty)
            .firstOrNull;

  /// Hands the message to [rooms]. What [editor] shows is added, and it is
  /// told when the message does not leave. False when nothing was posted.
  bool post(
    ManagementRoomsController rooms, {
    required String text,
    required List<ManagementAttachment> files,
    required ManagementEditorContextSource? editor,
  }) {
    final elsewhere = remote;
    final host = remoteHost(rooms);
    final agent = elsewhere?.profile(host);
    final toWorker = target?.bot == false || starts;
    // A worker gets the paths of the files typed with the message, after
    // "Attached files:", and both have to fit.
    final paths = toWorker && files.isNotEmpty ? 32 + files.length * 320 : 0;
    // What the editor shows stays on this computer for work done elsewhere.
    final composed = elsewhere != null
        ? text
        : editor?.compose(
                text,
                conversation: managementRoomSentKey([
                  if (target case final target?) target.id,
                  if (alsoTo.isNotEmpty) ...['', ''],
                ], starts: starts),
                // The most that the Host takes for a worker and for a Bot.
                maxBytes: toWorker ? 4096 - paths : 16 * 1024,
              ) ??
              text;
    if (editor != null) rooms.onLost = () => editor.forget('room');
    final sent = rooms.post(
      composed,
      project: elsewhere?.room ?? project(rooms),
      target: agent == null
          ? target
          : (bot: false, id: agent.id, name: agent.name),
      alsoTo: alsoTo,
      replyTo: replyTo?.id,
      quoted: replyTo,
      startIn: starts ? startIn : null,
      remote: elsewhere?.start(host),
      // What was chosen for another computer counts only while it takes it.
      choice: elsewhere == null || rooms.choosesModelOn(elsewhere.runtimeId)
          ? choice
          : (model: null, effort: null),
      join: join,
      // Never fewer than chosen. [canStart] waits while the Host takes none.
      attachments: files,
    );
    if (!sent) editor?.forget('room');
    return sent;
  }
}
