// An extension of the State calls setState for it.
// ignore_for_file: invalid_use_of_protected_member

part of 'management_room_view.dart';

extension _RoomViewComposer on _ManagementRoomViewState {
  KeyEventResult _key(KeyEvent event) {
    final keyboard = HardwareKeyboard.instance;
    final composing = _draft.value.composing;
    if (widget.touch ||
        event is KeyUpEvent ||
        keyboard.isShiftPressed ||
        keyboard.isControlPressed ||
        keyboard.isAltPressed ||
        keyboard.isMetaPressed ||
        composing.isValid && !composing.isCollapsed) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    final commands = _commands.suggestions;
    if (commands.items.isNotEmpty) {
      switch (key) {
        case LogicalKeyboardKey.arrowUp:
          commands.move(-1);
          return KeyEventResult.handled;
        case LogicalKeyboardKey.arrowDown:
          commands.move(1);
          return KeyEventResult.handled;
        case LogicalKeyboardKey.escape:
          commands.dismiss();
          return KeyEventResult.handled;
        case LogicalKeyboardKey.enter || LogicalKeyboardKey.tab
            when key == LogicalKeyboardKey.tab ||
                !commands.completes(_draft.words):
          _command(commands.items[commands.selected]);
          return KeyEventResult.handled;
      }
    }
    if (_offers.offered.isNotEmpty) {
      final step = switch (key) {
        LogicalKeyboardKey.arrowUp => -1,
        LogicalKeyboardKey.arrowDown => 1,
        _ => 0,
      };
      if (step != 0) {
        setState(() => _offers.move(step));
        return KeyEventResult.handled;
      }
      if (key == LogicalKeyboardKey.enter || key == LogicalKeyboardKey.tab) {
        _choose(_offers.offered[_offers.selected]);
        return KeyEventResult.handled;
      }
      if (key == LogicalKeyboardKey.escape) {
        setState(_offers.dismiss);
        return KeyEventResult.handled;
      }
    }
    if (managementTakesNextMessage(key) && _takeSuggestion()) {
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.escape &&
        (_to.target != null ||
            _to.replyTo != null ||
            _to.about != null ||
            _to.remote != null)) {
      setState(() {
        _clearRecipient();
        _to.about = null;
        _offer();
      });
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.escape && _covered == _Panel.relations) {
      _show(null);
      return KeyEventResult.handled;
    }
    if (_stopLead case final stop?
        when key == LogicalKeyboardKey.escape && event is KeyDownEvent) {
      stop();
      return KeyEventResult.handled;
    }
    final step = switch (key) {
      LogicalKeyboardKey.arrowUp => -1,
      LogicalKeyboardKey.arrowDown => 1,
      _ => 0,
    };
    if (step != 0 && _recall.step(_draft, step, () => _rooms.sentTexts)) {
      return KeyEventResult.handled;
    }
    if (key != LogicalKeyboardKey.enter) return KeyEventResult.ignored;
    if (event is KeyDownEvent) _send();
    return KeyEventResult.handled;
  }

  void _command(ManagementSuggestion item) {
    _draft.words = _commands.suggestions.choose(_draft.words, item);
    _focus.requestFocus();
  }

  Widget _worktreeChoice(BuildContext context) => Flexible(
    child: PopupMenuButton<String>(
      key: const Key('management-room-start-in'),
      tooltip: managementText(context, 'Where the Agent starts'),
      onSelected: (id) => setState(() {
        _to.startIn = id;
        _to.about = null;
      }),
      itemBuilder: (context) => [
        for (final worktree in _worktrees)
          PopupMenuItem(
            value: worktree.id,
            enabled: !worktree.busy,
            child: Text(_place(worktree.projectId, worktree.name)),
          ),
      ],
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 4),
        child: Text(
          switch (_startWorktree) {
            null => managementText(context, 'Choose a Worktree'),
            final chosen => _place(chosen.projectId, chosen.name),
          },
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: Theme.of(context).textTheme.bodySmall?.copyWith(
            color: _startWorktree == null
                ? Theme.of(context).colorScheme.error
                : null,
          ),
        ),
      ),
    ),
  );

  void _removeRemote() => setState(() {
    _to.remote = null;
    _to.choice = (model: null, effort: null);
    _offer();
  });

  /// The worktree of a new Agent already names its project.
  Widget? _projectChoice(BuildContext context) {
    if (_to.remote case final remote?) {
      return Flexible(
        child: ManagementProjectTag(
          name: remote.place,
          onRemove: _removeRemote,
        ),
      );
    }
    final name = _rooms.ofProject(_project)?.name;
    if (name == null) return null;
    return Flexible(
      child: ManagementProjectTag(
        name: name,
        onRemove: _to.about == null
            ? null
            : () => setState(() => _to.about = null),
      ),
    );
  }

  Widget _composer(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    return Padding(
      padding: const EdgeInsets.fromLTRB(8, 4, 8, 8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          ManagementEditorContextBar(
            source: ManagementEditorContextScope.of(context),
          ),
          if (_commands.suggestions.items.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(bottom: 6),
              child: ManagementSuggestionList(
                items: _commands.suggestions.items,
                selected: _commands.suggestions.selected,
                touch: widget.touch,
                onChosen: _command,
              ),
            )
          else if (_offers.offered.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(bottom: 6),
              child: ManagementSuggestionList(
                items: [
                  for (final offer in _offers.offered)
                    (
                      insert: offer.target.id,
                      title: offer.target.name,
                      detail: _detail(offer),
                    ),
                ],
                selected: _offers.selected,
                touch: widget.touch,
                // A computer, its project and why not, in full.
                stacked: widget.touch && _rooms.peers.isNotEmpty,
                unavailable: {
                  for (final (index, offer) in _offers.offered.indexed)
                    if (offer.closed != null) index,
                },
                onChosen: (item) => _choose(
                  _offers.offered.firstWhere(
                    (offer) => offer.target.id == item.insert,
                  ),
                ),
              ),
            ),
          if (_pairComputers case final pair?
              when _offers.offered.any((offer) => offer.project))
            Align(
              alignment: Alignment.centerLeft,
              child: TextButton(
                key: const Key('management-room-pair'),
                onPressed: pair,
                child: ManagementText('Pair Another Computer…'),
              ),
            ),
          Container(
            padding: const EdgeInsets.all(6),
            decoration: BoxDecoration(
              color: colors.secondaryContainer.withValues(alpha: 0.5),
              borderRadius: BorderRadius.circular(14),
              border: Border.all(color: colors.outlineVariant),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (_to.replyTo case final message?)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(8, 2, 8, 0),
                    child: Row(
                      children: [
                        Expanded(
                          child: Text(
                            '↪ ${(managementCardChoiceWords(context, _rooms.messages, message.id, message.text) ?? managementOwnAnswerWords(context, chatCardWords(message.text))).trim().split('\n').first}',
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: theme.textTheme.bodySmall,
                          ),
                        ),
                        if (widget.touch) _removeButton(context),
                      ],
                    ),
                  ),
                if (_files.items.isNotEmpty)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(6, 6, 6, 0),
                    child: ManagementAttachmentChips(
                      items: _files.items,
                      localFiles: widget.localFiles ?? !widget.touch,
                      onRemove: _files.remove,
                    ),
                  ),
                Focus(
                  canRequestFocus: false,
                  onKeyEvent: (_, event) => _key(event),
                  child: _pastes(
                    TextField(
                      key: const Key('management-room-input'),
                      controller: _draft,
                      focusNode: _focus,
                      minLines: 1,
                      maxLines: widget.touch ? 6 : 10,
                      style: managementBody(context),
                      contentInsertionConfiguration: _pastesPictures
                          ? managementPictureInsertion(_takeFiles)
                          : null,
                      contextMenuBuilder: _pasteMenu,
                      decoration: InputDecoration(
                        hintText:
                            _suggestion ??
                            managementText(
                              context,
                              'Write a message, @ for who, # for a project',
                            ),
                        suffixIcon: widget.touch && _suggestion != null
                            ? ManagementNextMessageButton(
                                key: const Key('management-room-suggestion'),
                                onPressed: _takeSuggestion,
                              )
                            : null,
                        filled: false,
                        border: InputBorder.none,
                        enabledBorder: InputBorder.none,
                        focusedBorder: InputBorder.none,
                        contentPadding: const EdgeInsets.fromLTRB(8, 6, 8, 6),
                        isDense: true,
                      ),
                    ),
                  ),
                ),
                if ((_rooms.loaded ? _unsendable : null) ?? _remoteProblem
                    case final problem?)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(8, 2, 8, 2),
                    child: ManagementText(
                      problem,
                      key: const Key('management-remote-problem'),
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: colors.error,
                      ),
                    ),
                  ),
                if (widget.offline && _mayWrite)
                  ManagementOfflineSendNote(
                    text: _needsHost
                        ? 'Offline. Starting an Agent waits for the connection.'
                        : 'Offline. It is sent once the connection is back.',
                  ),
                LayoutBuilder(
                  builder: (context, size) => _footer(context, size.maxWidth),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _pastes(Widget field) {
    final files = widget.pastedFiles;
    if (files == null || !_takesFiles) return field;
    return Actions(
      actions: {
        PasteTextIntent: ManagementPasteFilesAction(
          files,
          attach,
          failed: _pastesPictures
              ? (error) => _takeFiles(() => Future.error(error))
              : null,
        ),
      },
      child: field,
    );
  }

  bool get _pastesPictures =>
      widget.hasPastedFiles != null &&
      widget.pastedFiles != null &&
      _takesFiles;

  void _takeFiles(Future<List<ManagementAttachment>> Function() choose) {
    if (widget.canControl && _takesFiles) unawaited(_files.pick(choose));
  }

  Widget _pasteMenu(BuildContext context, EditableTextState field) =>
      _pastesPictures
      ? ManagementPasteMenu(
          field: field,
          hasFiles: widget.hasPastedFiles!,
          files: widget.pastedFiles!,
          take: _takeFiles,
        )
      : managementTextMenu(field);

  Widget? _attachButton(BuildContext context) {
    final pick = widget.pickFiles;
    if (pick == null || !_takesFiles) return null;
    final size = widget.touch ? 40.0 : 28.0;
    return IconButton(
      key: const Key('management-room-attach'),
      tooltip: managementText(context, 'Attach Files'),
      iconSize: 18,
      padding: EdgeInsets.zero,
      constraints: BoxConstraints.tightFor(width: size, height: size),
      style: IconButton.styleFrom(
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
        foregroundColor: Theme.of(context).colorScheme.onSurfaceVariant,
      ),
      onPressed: widget.canControl ? () => unawaited(_files.pick(pick)) : null,
      icon: const Icon(Icons.add),
    );
  }

  /// Each can be taken out alone.
  Widget _severalBots(BuildContext context) => Wrap(
    crossAxisAlignment: WrapCrossAlignment.center,
    spacing: 6,
    runSpacing: 4,
    children: [
      for (final target in _recipients)
        Container(
          key: ValueKey('management-recipient-${target.id}'),
          padding: const EdgeInsets.only(left: 8),
          decoration: BoxDecoration(
            border: Border.all(
              color: Theme.of(context).colorScheme.outlineVariant,
            ),
            borderRadius: BorderRadius.circular(6),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 160),
                child: Text(
                  '@${target.name}',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.bodySmall
                      ?.copyWith(color: ManagementColors.link),
                ),
              ),
              IconButton(
                tooltip: managementText(context, 'Remove {name}', {
                  'name': target.name,
                }),
                padding: EdgeInsets.zero,
                constraints: const BoxConstraints.tightFor(
                  width: 24,
                  height: 24,
                ),
                style: IconButton.styleFrom(
                  tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                ),
                icon: const Icon(Icons.close, size: 12),
                onPressed: () => _drop(target),
              ),
            ],
          ),
        ),
    ],
  );

  Widget _removeButton(BuildContext context) => IconButton(
    tooltip: managementText(context, 'Remove Recipient'),
    visualDensity: VisualDensity.compact,
    icon: const Icon(Icons.close, size: 14),
    onPressed: _removeRecipient,
  );
}
