// An extension of the State calls setState for it.
// ignore_for_file: invalid_use_of_protected_member

part of 'management_room_view.dart';

extension _RoomViewOffers on _ManagementRoomViewState {
  void _offer() {
    final remote = _remote;
    final target = _target ?? _rooms.leadTarget;
    _commands.update(
      _rooms,
      _draft.words,
      // What a command means depends on the one that gets it.
      !_starts && remote == null && _alsoTo.isEmpty && target?.bot == true
          ? target!.id
          : null,
    );
    final place = _draft.atTag ? null : managementCompletion(_draft.value);
    final project = _draft.atTag ? null : _projectBeingWritten;
    if (project == null) {
      _asked = false;
    } else if (!_asked && _rooms.peers.isNotEmpty) {
      _asked = true;
      _rooms.lookForRemoteProjects();
    }
    final before = _offered.elementAtOrNull(_selected)?.target.id;
    final toWorker = !_starts && _target?.bot == false;
    if (project != null && !_dismissed && !toWorker) {
      // A worker stays in the project of its work.
      final query = project.query.toLowerCase();
      _offered = [
        for (final room in _rooms.rooms)
          if (room.name.toLowerCase().contains(query))
            _Offer(
              target: (bot: false, id: room.projectId, name: room.name),
              project: true,
            ),
        ..._remoteProjects(project.query),
      ];
    } else if (!_dismissed &&
        place != null &&
        !place.command &&
        remote != null) {
      final query = place.query.toLowerCase();
      _offered = [
        for (final agent
            in _rooms.remoteHost(remote.runtimeId)?.profiles ??
                const <ManagementRemoteProfile>[])
          if (agent.name.toLowerCase().contains(query))
            _Offer(
              target: (bot: false, id: agent.id, name: agent.name),
              starts: true,
              remote: remote.choose(profileId: agent.id),
            ),
      ];
    } else if (_dismissed || place == null || place.command) {
      _offered = const [];
    } else {
      _lookForAgents();
      final query = place.query.toLowerCase();
      _offered = [
        for (final offer in <_Offer>[
          for (final target in _rooms.targets) _Offer(target: target),
          ..._joining(query),
          for (final agent in _rooms.agents)
            _Offer(
              target: (bot: false, id: agent.id, name: agent.name),
              starts: true,
            ),
        ])
          if (offer.target.name.toLowerCase().contains(query) ||
              _detail(offer).toLowerCase().contains(query))
            offer,
      ];
    }
    final kept = _offered.indexWhere((offer) => offer.target.id == before);
    final open = _offered.indexWhere((offer) => offer.closed == null);
    _selected = kept >= 0 && _offered[kept].closed == null
        ? kept
        : open < 0
        ? 0
        : open;
  }

  ({String query, int start})? get _projectBeingWritten =>
      managementHostProjectCompletion(_draft.value, [
        for (final peer in _rooms.peers) peer.name,
      ]);

  /// The projects of the other computers, each below its computer. One that
  /// cannot take work shows what it offered last, but not to be chosen.
  Iterable<_Offer> _remoteProjects(String query) => [
    for (final host in _rooms.remoteHosts) ...[
      if (host.projects.isEmpty &&
          managementMatchesRemote(query, host.name, ''))
        _Offer(
          target: (bot: false, id: host.room(''), name: host.name),
          project: true,
          closed:
              host.problem ??
              (host.looking
                  ? 'Checking...'
                  : 'It offers no project to this computer.'),
        ),
      for (final project in host.projects)
        if (managementMatchesRemote(query, host.name, project.name))
          _Offer(
            target: (
              bot: false,
              id: host.room(project.id),
              name: managementRemotePlace(host.name, project.name),
            ),
            project: true,
            remote: ManagementRemoteDraft.of(host, project),
            closed: host.problem,
          ),
      if (host.moreProjects)
        _Offer(
          target: (bot: false, id: host.room(''), name: host.name),
          project: true,
          closed: 'It has more than 500 projects. The rest are not listed and cannot be chosen here.',
        ),
    ],
  ];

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

  /// Agents nobody added yet. The list stays short until a name is written.
  Iterable<_Offer> _joining(String query) {
    if (!_rooms.offers('followAgents')) return const [];
    final found = [
      for (final agent
          in _rooms.openAgents.items ?? const <ManagementRoomAgent>[])
        if (agent.canJoin)
          _Offer(
            target: (bot: false, id: agent.tabId, name: agent.name),
            join: agent,
          ),
    ];
    return query.isEmpty ? found.take(3) : found;
  }

  String _detail(_Offer offer) {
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

  /// How many Bots one message can have, as the Host counts them.
  static const _maxBots = 10;

  /// Whether the choice joins the Bots named before instead of taking their
  /// place. On a phone only a name in the text counts as named.
  bool _joins(_Offer offer) =>
      _rooms.offers('severalBots') &&
      !offer.project &&
      !offer.starts &&
      offer.join == null &&
      offer.target.bot &&
      !_starts &&
      _join == null &&
      _target?.bot == true &&
      (!widget.touch || _draft.tag != null);

  void _take(_Offer offer) => setState(() {
    _notice = null;
    if (offer.remote case final remote?) {
      _clearRecipient();
      _about = null;
      _dropped = null;
      _remote = remote;
      _offer();
      return;
    }
    if (offer.project) {
      if (_remote != null) _choice = (model: null, effort: null);
      _remote = null;
      _about = offer.target.id;
      _dropped = null;
    } else {
      _clearRecipient();
      _target = offer.target;
      _starts = offer.starts;
      _join = offer.join;
      if (!_starts && !_target!.bot) _about = null;
    }
    final chosen = _startWorktree?.projectId;
    if (_starts && (chosen == null || chosen != _about)) {
      final project = _about ?? _rooms.project;
      final free = [
        for (final worktree in _rooms.startWorktrees)
          if (!worktree.busy &&
              (project == '' || worktree.projectId == project))
            worktree.id,
      ];
      // More than one is a decision, unless it was made before.
      _startIn = _about != null && free.contains(_dropped)
          ? _dropped
          : free.contains(_rooms.worktree)
          ? _rooms.worktree
          : free.singleOrNull;
    }
    _offer();
  });

  void _choose(_Offer offer) {
    if (offer.closed != null) return;
    final start = offer.project
        ? _projectBeingWritten?.start
        : managementCompletion(_draft.value)?.start;
    final joins = _joins(offer);
    final known = joins && _recipients.any((to) => to.id == offer.target.id);
    // Those chosen already stay, and what was typed with them.
    if (joins && !known && _recipients.length >= _maxBots) {
      setState(() => _notice = 'A message can go to at most 10 Bots.');
      return;
    }
    if (!joins) {
      _take(offer);
    } else if (!known) {
      setState(() {
        _notice = null;
        _alsoTo = [..._alsoTo, offer.target];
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
