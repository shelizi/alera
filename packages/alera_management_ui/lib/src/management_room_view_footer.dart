// An extension of the State calls setState for it.
// ignore_for_file: invalid_use_of_protected_member

part of 'management_room_view.dart';

extension _RoomViewFooter on _ManagementRoomViewState {
  /// The model and the thinking level of the Agent chosen there, where both
  /// computers can take them.
  Widget? _remoteModel() {
    final remote = _to.remote;
    final agent = remote?.profile(_remoteHost);
    if (remote == null ||
        agent == null ||
        !_rooms.choosesModelOn(remote.runtimeId)) {
      return null;
    }
    return ManagementWorkerPill.elsewhere(
      agentType: agent.agentType,
      choice: _to.choice,
      touch: widget.touch,
      agentIcon: widget.agentIcon,
      load: () => _rooms.client.remoteAgentModels(
        runtimeId: remote.runtimeId,
        profileId: agent.id,
      ),
      onChosen: widget.canControl
          ? (choice) => setState(() => _to.choice = choice)
          : null,
    );
  }

  /// The Agent and the worktree, as the other computer offers them.
  List<Widget> _remoteChoices(ManagementRemoteDraft remote) {
    final touch = widget.touch;
    final host = _remoteHost;
    void choose(ManagementRemoteDraft next) => setState(() {
      // A model of one Agent means nothing to another.
      if (next.profileId != remote.profileId) {
        _to.choice = (model: null, effort: null);
      }
      _to.remote = next;
      _offer();
    });
    return [
      ManagementRemoteChoice(
        touch: touch,
        key: const Key('management-remote-agent'),
        items: [
          for (final agent
              in host?.profiles ?? const <ManagementRemoteProfile>[])
            (id: agent.id, name: agent.name),
        ],
        chosen: switch (remote.profile(host)) {
          final agent? => managementText(context, 'New: {name}', {
            'name': agent.name,
          }),
          null => null,
        },
        hint: 'Choose an Agent',
        tooltip: 'Which Agent starts',
        onChosen: (id) => choose(remote.choose(profileId: id)),
      ),
      ManagementRemoteChoice(
        touch: touch,
        key: const Key('management-remote-worktree'),
        items: remote.worktrees(host),
        chosen: remote.worktree(host)?.name,
        hint: 'Choose a Worktree',
        tooltip: 'Where the Agent starts',
        onChosen: (id) => choose(remote.choose(workspaceId: id)),
      ),
    ];
  }

  /// Who gets it at the left, and who answers as the lead at the right.
  Widget _footer(BuildContext context, double width) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final target = _to.target;
    final name = target?.name ?? _rooms.leadName;
    final starting = _choosable;
    final twoLines = (_leadAnswers || starting != null) && width < 480;
    final attach = _attachButton(context);
    final stop = _stopLead;
    // A phone has no room to repeat that the lead gets it, or whoever is named
    // in the text. What the text does not tell is still said.
    final untagged =
        target != null &&
        target.id != _rooms.leadTarget?.id &&
        _draft.tag == null;
    final remote = _to.remote;
    // A phone shows where it goes in full, on lines of its own.
    final apartOnPhone = widget.touch && remote != null;
    final tellsWho =
        !widget.touch ||
        remote != null ||
        name == null ||
        _to.starts ||
        _to.join != null ||
        untagged;
    final tells = tellsWho || _to.about != null;
    final about = [
      if (!twoLines) ?attach,
      const SizedBox(width: 8),
      if (apartOnPhone)
        const Spacer()
      else if (remote != null)
        Expanded(
          child: Row(
            children: [
              for (final choice in _remoteChoices(remote))
                Flexible(child: choice),
              if (_remoteModel() case final model?) Flexible(child: model),
              ?_projectChoice(context),
            ],
          ),
        )
      else if (!tellsWho) ...[
        if (_to.about != null) ?_projectChoice(context),
        const Spacer(),
      ] else
        Expanded(
          child: _to.alsoTo.isNotEmpty
              ? _severalBots(context)
              : Text(
                  name == null
                      ? managementText(context, 'Note: nobody is asked to act')
                      : managementText(
                          context,
                          _to.starts
                              ? 'New: {name}'
                              : _to.join != null
                              ? 'Add to Chat and Send to: {name}'
                              : 'To: {name}',
                          {'name': name},
                        ),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: name == null
                        ? colors.onSurfaceVariant
                        : ManagementColors.link,
                  ),
                ),
        ),
      if (_to.starts) _worktreeChoice(context),
      if (_to.alsoTo.isNotEmpty && !widget.touch) const SizedBox(width: 8),
      if (remote == null && tellsWho && (_startWorktree == null || !_to.starts))
        ?_projectChoice(context),
      if (_to.alsoTo.isEmpty &&
          (widget.touch
              ? untagged
              : target != null || _to.replyTo != null || remote != null))
        _removeButton(context),
    ];
    // These give way, so the send button always stays in reach.
    final answers = [
      if (starting != null)
        Flexible(
          child: ManagementWorkerPill(
            agent: starting,
            choice: _to.choice,
            touch: widget.touch,
            agentIcon: widget.agentIcon,
            load: () => _rooms.client.roomAgentModels(starting.id),
            onChosen: widget.canControl
                ? (choice) => setState(() => _to.choice = choice)
                : null,
          ),
        ),
      if (_leadAnswers)
        Flexible(
          flex: 3,
          child: ManagementLeadPill(
            rooms: _rooms,
            touch: widget.touch,
            enabled: widget.canControl,
            agentIcon: widget.agentIcon,
          ),
        ),
      if (_leadAnswers && _rooms.leadGoesTo == null)
        ManagementContextRing(usage: _rooms.lead?.usage),
      if (_leadAnswers && _rooms.leadGoesTo == null)
        if (_rooms.lead?.cache case final cache?)
          Flexible(
            flex: 2,
            child: ManagementCacheTime(
              cache: cache,
              // The ring beside it tells the size where it is narrow.
              sized: width >= 420,
              onTap: widget.canControl && _rooms.keepWarm != null
                  ? _openChecks
                  : null,
            ),
          ),
    ];
    final send = Padding(
      padding: const EdgeInsets.only(left: 4),
      child: ManagementSendButton(
        key: const Key('management-room-send'),
        stops: stop != null,
        touch: widget.touch,
        onPressed: stop ?? (_empty || !_canStart || !_sends ? null : _send),
      ),
    );
    if (!twoLines) {
      final line = Row(
        children: [
          Expanded(child: Row(children: about)),
          ConstrainedBox(
            constraints: BoxConstraints(maxWidth: width * 0.55),
            child: Row(mainAxisSize: MainAxisSize.min, children: answers),
          ),
          send,
        ],
      );
      if (!apartOnPhone) return line;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          Wrap(
            spacing: 4,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              ..._remoteChoices(remote),
              ?_remoteModel(),
              ManagementProjectTag(
                name: remote.place,
                touch: true,
                onRemove: _removeRemote,
              ),
            ],
          ),
          line,
        ],
      );
    }
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (tells) Row(children: about),
        Row(
          children: [
            ?attach,
            Expanded(
              child: Row(
                mainAxisAlignment: MainAxisAlignment.end,
                children: answers,
              ),
            ),
            send,
          ],
        ),
      ],
    );
  }
}
