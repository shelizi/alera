// An extension of the State calls setState for it.
// ignore_for_file: invalid_use_of_protected_member

part of 'management_room_view.dart';

extension _RoomViewRecipients on _ManagementRoomViewState {
  ManagementRoomPlaceChoice? _choiceOf(ManagementRoomPlace place) => editable
      ? managementRoomPlaceChoice(
          _rooms,
          place,
          target: _target,
          starts: _starts,
        )
      : null;

  bool get _empty => _draft.untagged.trim().isEmpty && _files.items.isEmpty;

  /// Why what was chosen cannot be sent as it is. A Host may stop offering
  /// something, such as after a change to an older one. Nothing is left out
  /// unasked, so this waits for the user.
  String? get _unsendable {
    if (!_rooms.featuresKnown) return null;
    if (_files.items.isNotEmpty && !_takesFiles) {
      return 'This Host does not take files now. Remove them to send only the text.';
    }
    if (_alsoTo.isNotEmpty && !_rooms.offers('severalBots')) {
      return 'This Host sends to one Bot at a time. Keep only one.';
    }
    if (_join != null && !_rooms.offers('followAgents')) {
      return 'This Host cannot add Agents now. Choose someone else.';
    }
    return null;
  }

  void _clearRecipient() {
    _target = null;
    _alsoTo = const [];
    _replyTo = null;
    _starts = false;
    _startIn = null;
    _choice = (model: null, effort: null);
    _join = null;
    _remote = null;
  }

  ManagementRemoteHost? get _remoteHost => switch (_remote) {
    final remote? => _rooms.remoteHost(remote.runtimeId),
    null => null,
  };

  /// Why nothing can be sent to the other computer now.
  String? get _remoteProblem => _remote?.problem(
    _remoteHost,
    files: _takesFiles && _files.items.isNotEmpty,
  );

  /// Whether it can be sent as chosen, and a new Agent has everything it needs
  /// to start.
  bool get _canStart =>
      _unsendable == null &&
      // Nobody is written to before the new Host is known to have them.
      (identical(_recipientsFrom, _rooms.client) ||
          _target == null && _remote == null) &&
      switch (_remote) {
        final remote? =>
          _remoteProblem == null && remote.start(_remoteHost) != null,
        null => !_starts || _startWorktree != null,
      };

  /// Takes out whoever the Host of a new client does not have. The words stay.
  void _verifyRecipients() {
    final client = _rooms.client;
    if (identical(_recipientsFrom, client) || !_rooms.peopleCurrent) return;
    final adds = _rooms.offers('followAgents');
    if (_join != null && adds && !_rooms.openAgents.current) return;
    _recipientsFrom = client;
    if (_about case final about?
        when !managementIsRemoteProject(about) &&
            _rooms.ofProject(about) == null) {
      _about = null;
    }
    bool there(ManagementRoomTarget target) {
      if (_starts) return _rooms.agents.any((agent) => agent.id == target.id);
      // A Host that cannot add says so beside the message.
      if (_join case final join?) {
        return !adds || _rooms.openAgents.of(join.tabId) != null;
      }
      return _rooms.targets.any(
        (each) => each.id == target.id && each.bot == target.bot,
      );
    }

    final kept = [
      for (final target in _recipients)
        if (there(target)) target,
    ];
    final computerGone =
        _remote != null &&
        !_rooms.peers.any((peer) => peer.runtimeId == _remote!.runtimeId);
    if (!computerGone && kept.length == _recipients.length) return;
    final tagged = _draft.tag != null;
    if (computerGone || kept.isEmpty) {
      _clearRecipient();
    } else {
      _keepRecipients(kept);
    }
    final also = _alsoTo;
    _draft.unaddress();
    // A phone names those that stay in the text again.
    if (tagged && _target != null) {
      _alsoTo = also;
      _tagRecipient();
      for (final each in also) {
        _draft.address(each.name, added: true);
      }
    }
    // Kept here: the controller forgets its errors with the next thing it does.
    _notice = 'Those who are not on this Host were removed. Choose again.';
  }

  /// On a phone the recipient stands in the text. The lead gets everything
  /// else, so it is only named there when it was chosen by name.
  void _tagRecipient() {
    final target = _target;
    if (!widget.touch) return;
    final tag = '@${target?.name}';
    final at = RegExp('${RegExp.escape(tag)}(?=\\s|\$)')
        .firstMatch(_draft.text)
        ?.start;
    if (target == null || at == null && target.id == _rooms.leadTarget?.id) {
      _draft.unaddress();
    } else if (_draft.tag != tag) {
      if (at != null) {
        _draft.selection = TextSelection.collapsed(offset: at + tag.length);
      }
      _draft.address(target.name, start: at);
    }
  }

  /// Everyone the message is for, when somebody was chosen.
  List<ManagementRoomTarget> get _recipients => [?_target, ..._alsoTo];

  void _keepRecipients(List<ManagementRoomTarget> kept) {
    _target = kept.first;
    _alsoTo = kept.sublist(1);
  }

  /// Deleting the last name leaves the message to the lead, also as an answer.
  void _tagDeleted() {
    final named = _draft.tags;
    final kept = [
      for (final target in _recipients)
        if (named.contains('@${target.name}')) target,
    ];
    if (kept.isNotEmpty) return _keepRecipients(kept);
    final reply = _replyTo;
    _clearRecipient();
    if (reply == null) return;
    _replyTo = reply;
    _target = _rooms.leadTarget;
  }

  void _drop(ManagementRoomTarget target) => setState(() {
    _notice = null;
    _keepRecipients([
      for (final each in _recipients)
        if (each != target) each,
    ]);
    _offer();
  });

  void _removeRecipient() {
    setState(_clearRecipient);
    _draft.unaddress();
    setState(_offer);
  }

  /// Whether the message being written goes to the lead, which may still have
  /// to be set up.
  bool get _leadAnswers =>
      _rooms.canSaveLead &&
      _remote == null &&
      !_starts &&
      _alsoTo.isEmpty &&
      (_target == null || _target!.bot && _target!.id == _rooms.lead?.id);

  /// Shown faintly in the empty composer, and never sent by itself.
  String? get _suggestion {
    final lead = _rooms.lead;
    final text = lead?.suggestion;
    return _draft.text.isEmpty &&
            _leadAnswers &&
            _replyTo == null &&
            widget.canControl &&
            lead?.works != true &&
            text != _oldSuggestion
        ? text
        : null;
  }

  bool _takeSuggestion() {
    final text = _suggestion;
    if (text == null) return false;
    managementWriteNextMessage(_draft, text);
    return true;
  }

  void _offerLead() {
    if (widget.canControl) {
      unawaited(_rooms.offerLead(managementLeadDefaults(context)));
    }
  }

  void _checkLead() {
    if (!mounted) return;
    unawaited(_rooms.checkLeadAgain(managementLeadDefaults(context)));
  }

  /// What the message will be about.
  String get _project =>
      _join?.projectId ??
      _rooms.projectOf(
        target: _starts ? null : _target,
        reply: _replyTo,
        startIn: _starts ? _startIn : null,
        chosen: _about,
      );

  /// Where a new Agent can start, those of the chosen project first.
  List<ManagementRoomStartWorktree> get _worktrees {
    final all = _rooms.startWorktrees;
    return [
      ...all.where((worktree) => worktree.projectId == _about),
      ...all.where((worktree) => worktree.projectId != _about),
    ];
  }

  /// Another worker may have taken the chosen worktree in the meantime.
  ManagementRoomStartWorktree? get _startWorktree => _rooms.startWorktrees
      .where((worktree) => worktree.id == _startIn && !worktree.busy)
      .firstOrNull;

  /// The Agent that starts, when something can be chosen for it.
  ManagementRoomStartAgent? get _choosable => !_starts
      ? null
      : _rooms.agents
            .where((agent) => agent.id == _target?.id)
            .where((agent) => agent.choosesModel || agent.efforts.isNotEmpty)
            .firstOrNull;
}
