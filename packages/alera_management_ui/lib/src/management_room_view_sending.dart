// An extension of the State calls setState for it.
// ignore_for_file: invalid_use_of_protected_member

part of 'management_room_view.dart';

extension _RoomViewSending on _ManagementRoomViewState {
  /// Whoever wrote it, or got it from the user. A result is answered to the
  /// Bot that checks it, which tells the Agent. The lead takes the rest.
  ManagementRoomTarget? _replyTarget(ManagementRoomMessage message) {
    final id = message.author == ManagementRoomAuthor.user
        ? message.target?.id
        : message.event == ManagementAssignmentState.reported
        ? switch (_rooms.worker(message.assignmentId)) {
            final worker? when !worker.ofUser && worker.botId.isNotEmpty =>
              worker.botId,
            _ => message.authorId,
          }
        : message.authorId;
    return _rooms.targets.where((target) => target.id == id).firstOrNull ??
        _rooms.leadTarget;
  }

  void _reply(ManagementRoomMessage message, ManagementRoomTarget target) {
    setState(() {
      _clearRecipient();
      _about = null;
      _replyTo = message;
      _target = target;
      _offer();
    });
    _tagRecipient();
    _focus.requestFocus();
  }

  /// Starting or adding an Agent is not queued: it needs the Host now.
  bool get _needsHost => _starts || _remote != null || _join != null;

  /// Offline it can still be sent, and then waits.
  bool get _sends =>
      _mayWrite && (widget.canControl || widget.offline && !_needsHost);

  /// Puts a waiting message back into the composer.
  void _editWaiting(String id) {
    final taken = _rooms.takeWaiting(id);
    if (taken == null) return;
    final written = _draft.words.text;
    final words = taken.text;
    _draft.words = TextEditingValue(
      text: written.isEmpty ? words : '$written\n\n$words',
      selection: TextSelection.collapsed(
        offset: (written.isEmpty ? 0 : written.length + 2) + words.length,
      ),
    );
    if (taken.attachments.isNotEmpty) _files.add(taken.attachments);
    setState(() {
      _clearRecipient();
      _target = taken.target;
      _alsoTo = taken.alsoTo;
      _replyTo = switch (taken.replyTo) {
        final replied? => _rooms.message(replied),
        null => null,
      };
      _about = taken.projectId.isEmpty ? null : taken.projectId;
    });
    _tagRecipient();
    _focus.requestFocus();
  }

  /// The message shows at once, so the composer is free for the next one.
  void _send() {
    final text = _draft.words.text.trim();
    if (_empty || !_sends || !_canStart) return;
    final remote = _remote;
    final agent = remote?.profile(_remoteHost);
    final suggested = _rooms.lead?.suggestion;
    // What the editor shows stays on this computer for work done elsewhere.
    final editor = ManagementEditorContextScope.of(context);
    final toWorker = _target?.bot == false || _starts;
    // A worker gets the paths of the files typed with the message, after
    // "Attached files:", and both have to fit.
    final paths = toWorker && _files.items.isNotEmpty
        ? 32 + _files.items.length * 320
        : 0;
    final composed = remote != null
        ? text
        : editor?.compose(
                text,
                conversation: managementRoomSentKey([
                  if (_target case final target?) target.id,
                  if (_alsoTo.isNotEmpty) ...['', ''],
                ], starts: _starts),
                // The most that the Host takes for a worker and for a Bot.
                maxBytes: toWorker ? 4096 - paths : 16 * 1024,
              ) ??
              text;
    if (editor != null) _rooms.onLost = () => editor.forget('room');
    final sent = _rooms.post(
      composed,
      project: remote?.room ?? _project,
      target: agent == null
          ? _target
          : (bot: false, id: agent.id, name: agent.name),
      alsoTo: _alsoTo,
      replyTo: _replyTo?.id,
      startIn: _starts ? _startIn : null,
      remote: remote?.start(_remoteHost),
      // What was chosen for another computer counts only while it takes it.
      choice: remote == null || _rooms.choosesModelOn(remote.runtimeId)
          ? _choice
          : (model: null, effort: null),
      join: _join,
      // Never fewer than chosen. [_canStart] waits while the Host takes none.
      attachments: _files.items,
    );
    if (!sent) {
      editor?.forget('room');
      return;
    }
    if (_rooms.lastSent case final id?) _sentHere.add(id);
    _files.clear();
    _dropped = null;
    _recall.reset();
    _oldSuggestion = suggested;
    _draft.clear();
    setState(() {
      _clearRecipient();
      _about = null;
      _panel = null;
      _notice = null;
    });
    _giveUp();
    _messages.currentState?.toEnd();
  }

  bool _takesBack(ManagementRoomMessage message) =>
      _rooms.offers('recall') && message.outbound.canTakeBack;

  /// Brings the words back into the composer, before those written since.
  Future<void> _undo(ManagementRoomMessage message) async {
    final (undone, made) = await _rooms.undo(message);
    if (!undone || !mounted) return;
    final since = _draft.text;
    final text = [message.text, if (since.trim().isNotEmpty) since].join('\n');
    final fresh = _empty;
    if (fresh) {
      _draft.clear();
      setState(() {
        _clearRecipient();
        _target = message.target;
        _alsoTo = [for (final each in message.targets.skip(1)) each.target];
        _replyTo = _rooms.message(message.replyTo);
        _about = message.projectId.isEmpty ? null : message.projectId;
        _offer();
      });
    }
    _files.add(made?.attachments ?? const []);
    _draft.value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: message.text.length),
    );
    if (fresh) {
      _tagRecipient();
      if (widget.touch && _alsoTo.isNotEmpty) {
        // The lead is named too, because it is not the only one.
        if (_draft.tag == null) _draft.address(_target!.name);
        for (final each in _alsoTo) {
          _draft.address(each.name, added: true);
        }
      }
    }
    _focus.requestFocus();
  }

  /// Puts a task another computer did not take back into the composer, so
  /// that something else can be chosen. It is sent as a new message.
  Future<void> _sendElsewhereAgain(ManagementRoomMessage message) async {
    final made = _rooms.remoteTask(message.id);
    final there = _rooms.worker(message.id);
    final runtimeId = made?.remote?.runtimeId ?? there?.remote?.runtimeId;
    if (runtimeId == null) return;
    if (!_empty) {
      _rooms.report('Send or clear what you are writing first.');
      return;
    }
    if (_rooms.remoteHost(runtimeId) == null) {
      await _rooms.findRemoteProjects();
    }
    if (!mounted || !_empty) return;
    final host = _rooms.remoteHost(runtimeId);
    final project = host?.projects
        .where((project) => host.room(project.id) == message.projectId)
        .firstOrNull;
    if (host == null || project == null) {
      _rooms.report('The other computer does not offer this project any more.');
      return;
    }
    final kept = made?.remote;
    setState(() {
      _clearRecipient();
      _about = null;
      _dropped = null;
      _remote = ManagementRemoteDraft.of(host, project).choose(
        workspaceId:
            kept?.workspaceId ??
            project.worktrees
                .where((tree) => tree.name == there?.workspaceName)
                .singleOrNull
                ?.id,
        profileId:
            kept?.profileId ??
            host.profiles
                .where((agent) => agent.name == there?.profileName)
                .singleOrNull
                ?.id,
      );
      _offer();
    });
    _files.add(
      made?.attachments ??
          [
            for (final file in message.attachments)
              if (file.ready && !file.deleted) file,
          ],
    );
    _draft.value = TextEditingValue(
      text: message.text,
      selection: TextSelection.collapsed(offset: message.text.length),
    );
    _focus.requestFocus();
  }
}
