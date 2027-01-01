import 'dart:async';
import 'dart:math' as math;

import 'package:alera_management/alera_management.dart';
import 'package:uuid/uuid.dart';

import 'management_host_reason.dart';
import 'management_room_agents_controller.dart';
import 'management_room_answers.dart';
import 'management_room_work_actions.dart';

/// Seconds between tries while the Host does not answer.
const managementRoomTryAgainAfter = [2, 5, 10, 20];

class _NotConfirmed implements Exception {
  const _NotConfirmed();
}

/// What the user sent and the Host has not confirmed: it waits while the Host
/// is unreachable and leaves in the order in which it was written. Waiting
/// answers leave on the same line.
class ManagementRoomOutbox {
  ManagementRoomOutbox({
    required this.client,
    required this.answers,
    required this.agents,
    required this.ready,
    required this.starting,
    required this.leftOut,
    required this.uploadChat,
    required this.worker,
    required this.confirmed,
    required this.undoes,
    required this.delivered,
    required this.reload,
    required this.disposed,
    required this.notify,
  });

  final ManagementAgentClient Function() client;
  final ManagementRoomAnswers Function() answers;

  /// Adds the Agent that a message is for before it gets the message.
  final ManagementRoomAgents agents;

  /// Whether the group chat was read, so that something can be sent to it.
  final bool Function() ready;

  /// Told when a message is about to leave.
  final void Function(ManagementRoomOutgoing outgoing) starting;

  /// Why this Host cannot take it as it is, or null.
  final String? Function(ManagementRoomOutgoing outgoing) leftOut;

  /// The chat that holds the files of a message.
  final String? Function(ManagementRoomOutgoing outgoing) uploadChat;
  final ManagementAssignment? Function(String id) worker;

  /// Sends an order to work on another computer, which may ask the user.
  final Future<bool> Function(
    String work,
    ManagementPeerOrder order,
    Future<void> Function(bool confirmed) send,
  )
  confirmed;
  final bool Function() undoes;

  /// Takes over what the Host stored, before the message leaves the queue.
  final Future<void>? Function(
    ManagementRoomOutgoing outgoing,
    ManagementRoomMessage? stored,
  )
  delivered;

  /// Reads the messages again.
  final void Function() reload;
  final bool Function() disposed;
  final void Function() notify;

  /// In the order in which they were sent.
  List<ManagementRoomOutgoing> items = [];
  Future<void> _line = Future.value();

  /// Ends once what is on the line has left.
  Future<void> get line => _line;

  /// Further messages of work on another computer wait only for each other:
  /// one of them may wait for the user to answer.
  final _workLines = <String, Future<void>>{};

  /// Those in [_line] or on their way now.
  final _sending = <String>{};

  bool offline = false;
  bool forbidden = false;

  /// Sends again what got no answer while the link still looks there.
  Timer? _sendAgain;
  int _unanswered = 0;

  Future<bool> Function()? _writeDown;
  bool _toldFiles = false;

  /// Takes the lists of whoever keeps them while the view is closed. [kept] is
  /// told when they have to be written down again, and [ready] ends once what an
  /// earlier start left is there.
  void keepIn(
    List<ManagementRoomOutgoing> outgoing, {
    Map<String, ManagementWaitingAnswer>? waitingAnswers,
    Future<bool> Function()? kept,
    Future<void>? ready,
  }) {
    _writeDown = kept;
    if (waitingAnswers != null &&
        !identical(waitingAnswers, answers().waiting)) {
      waitingAnswers.addAll(answers().waiting);
      answers().waiting = waitingAnswers;
    }
    if (!identical(outgoing, items)) {
      outgoing.addAll(items);
      items = outgoing;
    }
    if (ready == null) return;
    unawaited(
      ready.then((_) {
        if (disposed()) return;
        _mark();
        notify();
        sendWaiting();
      }),
    );
  }

  void keepWaiting() => unawaited(
    _writeDown?.call().then((leftOut) {
      if (leftOut && !_toldFiles && !disposed()) {
        answers().notice = 'No room to keep the files of waiting messages. A reload loses them.';
        notify();
      }
      _toldFiles = leftOut;
    }),
  );

  /// Whether the Host cannot be asked, and whether the user may not write. True
  /// when what waits may leave again; the caller then calls [sendWaiting].
  bool block({required bool offline, required bool forbidden}) {
    final back = (this.offline || this.forbidden) && !offline && !forbidden;
    this.offline = offline;
    this.forbidden = forbidden;
    _mark();
    return back;
  }

  void _mark() {
    for (final each in items) {
      each
        ..offline = offline
        ..forbidden = forbidden;
    }
  }

  /// Whether nothing is taken. Only words and files wait: starting or adding an
  /// Agent needs the Host now.
  bool refuses({required bool needsHost}) => forbidden || offline && needsHost;

  /// Sends it, or keeps it while the Host is unreachable.
  void add(ManagementRoomOutgoing outgoing) {
    items.add(outgoing);
    if (offline) {
      outgoing
        ..waiting = true
        ..offline = true;
      keepWaiting();
      notify();
    } else {
      _send(outgoing);
    }
  }

  /// Sends a message again that could not be sent. False when it is not here.
  bool retry(String id) {
    for (final outgoing in items) {
      if (outgoing.id != id) continue;
      if (outgoing.problem != null) _send(outgoing);
      return true;
    }
    return false;
  }

  /// Takes a message that was never handed to the Host out of the queue, to be
  /// written again. Null once it may have left.
  ManagementRoomOutgoing? takeWaiting(String id) {
    final taken = items
        .where((each) => each.id == id && each.waiting && !each.unconfirmed)
        .firstOrNull;
    if (taken == null) return null;
    items.remove(taken);
    keepWaiting();
    notify();
    return taken;
  }

  void discard(String id) {
    items.removeWhere((outgoing) => outgoing.id == id);
    keepWaiting();
    notify();
  }

  /// Drops those the Host turns out to have. True when there were any; the
  /// caller then calls [keepWaiting].
  bool arrived(List<ManagementRoomMessage> stored) {
    final before = items.length;
    items.removeWhere(
      (outgoing) => stored.any((message) => message.id == outgoing.id),
    );
    return items.length < before;
  }

  /// Whether [error] leaves open what the Host would say.
  bool noAnswer(Object error) =>
      error is ManagementUnanswered ||
      error is TimeoutException ||
      offline && managementHostReason(error) == null;

  /// With the link lost, what waits leaves when it is back. It may also be the
  /// error that comes first, or a link that never shows as lost.
  void sendLater() {
    if (disposed() || _sendAgain?.isActive == true) return;
    final wait =
        managementRoomTryAgainAfter[math.min(
          _unanswered++,
          managementRoomTryAgainAfter.length - 1,
        )];
    _sendAgain = Timer(Duration(seconds: wait), sendWaiting);
  }

  /// What waits goes out in the order in which it was written: first what the
  /// Host may already have, with the same ID, then the rest, joined where the
  /// readers are the same.
  void sendWaiting() {
    if (disposed() || offline || forbidden) return;
    for (final answer in [...answers().waiting.values]) {
      if (_sending.add(answer.id)) {
        _line = _line.then(
          (_) => answers()
              .send(answer)
              .whenComplete(() => _sending.remove(answer.id)),
        );
      }
    }
    if (!ready()) return;
    final next = <ManagementRoomOutgoing>[];
    var together = <ManagementRoomOutgoing>[];
    void join() {
      next.addAll(managementMergeWaiting(together, () => const Uuid().v4()));
      together = [];
    }

    final send = <ManagementRoomOutgoing>[];
    for (final each in items) {
      if (each.waiting && !_sending.contains(each.id)) {
        together.add(each);
        continue;
      }
      join();
      next.add(each);
    }
    join();
    for (final each in next) {
      if ((each.waiting || each.unconfirmed) && !_sending.contains(each.id)) {
        send.add(each);
      }
    }
    if (send.isEmpty) return;
    items
      ..clear()
      ..addAll(next);
    for (final each in send) {
      // Its ID is fixed from here on, whatever happens to the app.
      each
        ..waiting = false
        ..unconfirmed = true;
    }
    keepWaiting();
    send.forEach(_send);
  }

  /// One after the other, so the Host stores them in this order. A start takes
  /// long and holds up nothing.
  void _send(ManagementRoomOutgoing outgoing) {
    _sending.add(outgoing.id);
    outgoing.problem = null;
    starting(outgoing);
    final target = outgoing.target;
    final elsewhere =
        target != null && !target.bot && worker(target.id)?.remote != null
        ? target.id
        : null;
    Future<void> deliver() =>
        _deliver(outgoing)
            .whenComplete(() => _sending.remove(outgoing.id))
            .whenComplete(keepWaiting);
    if (outgoing.startIn != null || outgoing.remote != null) {
      unawaited(deliver());
    } else if (elsewhere != null) {
      _workLines[elsewhere] = (_workLines[elsewhere] ?? Future.value()).then(
        (_) => deliver(),
      );
    } else {
      _line = _line.then((_) => deliver());
    }
  }

  /// An upload belongs to a chat: that of the Bot asked, or of the lead.
  Future<void> _upload(ManagementRoomOutgoing outgoing) async {
    if (outgoing.attachments.every((file) => file.ready)) return;
    final chat = uploadChat(outgoing);
    if (chat == null) throw StateError('No chat holds uploads');
    for (final (index, file) in outgoing.attachments.indexed) {
      if (file.ready) continue;
      final saved = await client().upload(chat, const Uuid().v4(), file);
      outgoing.attachments = [...outgoing.attachments]..[index] = saved;
    }
  }

  Future<void> _deliver(ManagementRoomOutgoing outgoing) async {
    // The link went while it waited for its turn.
    if ((offline || forbidden) && outgoing.isPlain) {
      outgoing.waiting = !outgoing.unconfirmed;
      return notify();
    }
    // Taken back before its turn came.
    if (!items.contains(outgoing)) return;
    final startIn = outgoing.startIn;
    // Also one that waited while the Host was changed.
    final refused = leftOut(outgoing);
    if (refused != null) {
      outgoing.problem = refused;
      return notify();
    }
    try {
      await _upload(outgoing);
    } catch (error) {
      if (outgoing.isPlain && noAnswer(error)) {
        outgoing
          ..waiting = true
          ..unconfirmed = false;
        sendLater();
        return notify();
      }
      outgoing.problem = 'The files could not be sent. Try again.';
      return notify();
    }
    if (outgoing.join case final join?) {
      final added = await agents.follow(join);
      if (added == null) {
        outgoing.problem =
            agents.error ?? 'The Agent could not be added. It may be closed.';
        return notify();
      }
      outgoing.join = null;
      outgoing.target = (
        bot: false,
        id: added.assignmentId!,
        name: outgoing.target!.name,
      );
    }
    // A further message for work on another computer.
    final elsewhere = switch (outgoing.target) {
      (bot: false, :final id, name: _) =>
        worker(id)?.remote != null ? id : null,
      _ => null,
    };
    if (outgoing.isPlain) {
      // Written down before it leaves, so a restart cannot send it twice.
      outgoing.unconfirmed = true;
      keepWaiting();
    }
    try {
      final remote = outgoing.remote;
      Future<ManagementRoomMessage?> post(bool agreed) =>
          client().postRoomMessage(
            id: outgoing.id,
            projectId: outgoing.projectId,
            workspaceId: outgoing.workspaceId,
            text: outgoing.text,
            target: outgoing.target,
            alsoTo: outgoing.alsoTo,
            replyTo: outgoing.replyTo,
            attachments: outgoing.attachments,
            undo: undoes(),
            confirmed: agreed,
          );
      Future<ManagementRoomMessage?> further() async {
        ManagementRoomMessage? stored;
        final sent = await confirmed(
          elsewhere!,
          ManagementPeerOrder.send,
          (agreed) async => stored = await post(agreed),
        );
        if (!sent) throw const _NotConfirmed();
        return stored;
      }

      final stored = await (remote != null
          ? client().startRemoteRoomWorker(
              choice: outgoing.choice,
              id: outgoing.id,
              start: remote,
              text: outgoing.text,
              attachments: outgoing.attachments,
            )
          : elsewhere != null
          ? further()
          : startIn == null
          ? post(false)
          : client().startRoomWorker(
              id: outgoing.id,
              projectId: outgoing.projectId,
              workspaceId: startIn,
              profileId: outgoing.target!.id,
              text: outgoing.text,
              choice: outgoing.choice,
              attachments: outgoing.attachments,
            ));
      final reading = delivered(outgoing, stored);
      if (reading != null) await reading;
      items.remove(outgoing);
      _unanswered = 0;
      reload();
    } on _NotConfirmed {
      // The words stay, and Retry asks again.
      outgoing.unconfirmed = false;
      outgoing.problem =
          'Not sent. Someone on the other computer is in charge of this work.';
    } catch (error) {
      // Without an answer of the Host it is not known whether it arrived.
      outgoing.unconfirmed =
          outgoing.isPlain && (offline || managementHostReason(error) == null);
      if (outgoing.isPlain && noAnswer(error)) {
        sendLater();
        return notify();
      }
      outgoing.problem = elsewhere != null
          ? managementHostReason(error) ?? 'The message could not be sent to the other computer. Try again.'
          : outgoing.remote != null
          ? managementHostReason(error) ??
                'The work could not be sent to the other computer. Try again.'
          : startIn == null
          ? 'The message could not be sent. The recipient may be gone.'
          : outgoing.choice == (model: null, effort: null)
          ? 'The Agent could not start. The worktree may be in use.'
          : 'The Agent could not start. The worktree may be in use, or the Agent does not take this model or thinking level.';
    }
    notify();
  }

  void dispose() => _sendAgain?.cancel();
}
