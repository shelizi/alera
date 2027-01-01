// An extension of the State calls setState for it.
// ignore_for_file: invalid_use_of_protected_member

part of 'management_room_view.dart';

extension _RoomViewOffers on _ManagementRoomViewState {
  /// Null once there is a computer to choose.
  VoidCallback? get _pairComputers =>
      widget.otherComputers && _rooms.loaded && _rooms.peers.isEmpty
      ? widget.onPairComputers
      : null;

  void _offer() {
    final target = _to.target ?? _rooms.leadTarget;
    _commands.update(
      _rooms,
      _draft.words,
      // What a command means depends on the one that gets it.
      !_to.starts &&
              _to.remote == null &&
              _to.alsoTo.isEmpty &&
              target?.bot == true
          ? target!.id
          : null,
    );
    _offers.update(
      _rooms,
      _draft,
      _to,
      detail: _detail,
      lookForAgents: _lookForAgents,
    );
  }

  /// Kept up to date from the first time somebody is named.
  void _lookForAgents() {
    if (_looksForAgents || !_rooms.offers('followAgents')) return;
    _looksForAgents = true;
    _rooms.openAgents.addListener(_agentsChanged);
  }

  void _forgetAgents(ManagementRoomsController rooms) {
    if (_looksForAgents) rooms.openAgents.removeListener(_agentsChanged);
    _looksForAgents = false;
  }

  String _detail(ManagementRoomOffer offer) {
    if (offer.join case final agent?) {
      return [
        managementText(context, 'Not in the chat yet, added when you send'),
        agent.agentName,
        agent.place,
      ].where((part) => part.isNotEmpty).join(' · ');
    }
    final target = offer.target;
    if (offer.closed case final reason?) return managementText(context, reason);
    if (offer.remote case final remote?) {
      if (!offer.project) {
        return managementText(context, 'Start a New Agent on {name}', {
          'name': remote.hostName,
        });
      }
      final looking = _rooms.remoteHost(remote.runtimeId)?.looking ?? false;
      return looking ? managementText(context, 'Checking...') : '';
    }
    if (offer.project) {
      return _rooms.peers.isEmpty
          ? ''
          : managementText(context, 'This Computer');
    }
    if (offer.starts) {
      final agent = _rooms.agents
          .where((agent) => agent.id == target.id)
          .firstOrNull;
      return managementText(
        context,
        agent?.saved ?? false
            ? 'Start a New Agent from Your Profile'
            : 'Start a New Agent',
      );
    }
    if (target.bot) return 'Bot';
    final worker = _rooms.worker(target.id);
    return [
      if (worker?.workerBotId != null) 'Bot',
      worker?.title ?? '',
      _place(worker?.projectId, worker?.workspaceName ?? ''),
    ].where((part) => part.isNotEmpty).join(' · ');
  }

  String _place(String? project, String worktree) => [
    ?_rooms.ofProject(project)?.name,
    worktree,
  ].where((part) => part.isNotEmpty).join(' / ');

  /// Whether the choice joins the Bots named before. On a phone only a name in
  /// the text counts as named.
  bool _joins(ManagementRoomOffer offer) =>
      _to.joins(offer, _rooms, named: !widget.touch || _draft.tag != null);

  void _take(ManagementRoomOffer offer) => setState(() {
    _notice = null;
    _to.take(offer, _rooms);
    _offer();
  });

  void _choose(ManagementRoomOffer offer) {
    if (offer.closed != null) return;
    final start = offer.project
        ? ManagementRoomOffers.projectBeingWritten(_rooms, _draft.value)?.start
        : managementCompletion(_draft.value)?.start;
    final joins = _joins(offer);
    final known = joins && _recipients.any((to) => to.id == offer.target.id);
    // Those chosen already stay, and what was typed with them.
    if (joins &&
        !known &&
        _recipients.length >= ManagementRoomAddress.maxBots) {
      setState(() => _notice = 'A message can go to at most 10 Bots.');
      return;
    }
    if (!joins) {
      _take(offer);
    } else if (!known) {
      setState(() {
        _notice = null;
        _to.alsoTo = [..._to.alsoTo, offer.target];
        _offer();
      });
    }
    if (start != null &&
        widget.touch &&
        !offer.project &&
        offer.remote == null &&
        !known) {
      _draft.address(offer.target.name, start: start, added: joins);
    } else if (start != null) {
      // The choice is shown beside the text, not inside it.
      final value = _draft.value;
      final after = value.text.substring(value.selection.baseOffset);
      _draft.value = TextEditingValue(
        text: value.text.substring(0, start) + after,
        selection: TextSelection.collapsed(offset: start),
      );
    }
    _focus.requestFocus();
  }
}
