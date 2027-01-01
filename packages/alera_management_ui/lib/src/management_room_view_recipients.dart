// An extension of the State calls setState for it.
// ignore_for_file: invalid_use_of_protected_member

part of 'management_room_view.dart';

extension _RoomViewRecipients on _ManagementRoomViewState {
  ManagementRoomPlaceChoice? _choiceOf(ManagementRoomPlace place) => editable
      ? managementRoomPlaceChoice(
          _rooms,
          place,
          target: _to.target,
          starts: _to.starts,
        )
      : null;

  bool get _empty => _draft.untagged.trim().isEmpty && _files.items.isEmpty;

  String? get _unsendable => _to.unsendable(
    _rooms,
    hasFiles: _files.items.isNotEmpty,
    takesFiles: _takesFiles,
  );

  void _clearRecipient() => _to.clearRecipient();

  ManagementRemoteHost? get _remoteHost => _to.remoteHost(_rooms);

  /// Why nothing can be sent to the other computer now.
  String? get _remoteProblem =>
      _to.remoteProblem(_rooms, files: _takesFiles && _files.items.isNotEmpty);

  bool get _canStart => _to.canStart(
    _rooms,
    hasFiles: _files.items.isNotEmpty,
    takesFiles: _takesFiles,
    // Offline it only waits, for the Host that had the recipients.
    known:
        identical(_recipientsFrom, _rooms.client) ||
        widget.offline && identical(_recipientsIn, _rooms),
  );

  /// Takes out whoever the Host of a new client does not have. The words stay.
  void _verifyRecipients() {
    final client = _rooms.client;
    if (identical(_recipientsFrom, client) || !_rooms.peopleCurrent) return;
    final adds = _rooms.offers('followAgents');
    if (_to.join != null && adds && !_rooms.openAgents.current) return;
    _recipientsFrom = client;
    _recipientsIn = _rooms;
    final tagged = _draft.tag != null;
    final nobody = _to.leaveOutMissing(_rooms);
    if (nobody == null) return;
    final also = _to.alsoTo;
    _draft.unaddress();
    // A phone names those that stay in the text again.
    if (tagged && _to.target != null) {
      _to.alsoTo = also;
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
    final target = _to.target;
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

  List<ManagementRoomTarget> get _recipients => _to.recipients;

  void _keepRecipients(List<ManagementRoomTarget> kept) => _to.keep(kept);

  void _tagDeleted() => _to.tagDeleted(_draft.tags, _rooms.leadTarget);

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
      _to.remote == null &&
      !_to.starts &&
      _to.alsoTo.isEmpty &&
      (_to.target == null ||
          _to.target!.bot && _to.target!.id == _rooms.lead?.id);

  /// Shown faintly in the empty composer, and never sent by itself.
  String? get _suggestion {
    final lead = _rooms.lead;
    final text = lead?.suggestion;
    return _draft.text.isEmpty &&
            _leadAnswers &&
            _to.replyTo == null &&
            _mayWrite &&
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

  String get _project => _to.project(_rooms);

  List<ManagementRoomStartWorktree> get _worktrees => _to.worktrees(_rooms);

  ManagementRoomStartWorktree? get _startWorktree => _to.startWorktree(_rooms);

  ManagementRoomStartAgent? get _choosable => _to.choosable(_rooms);
}
