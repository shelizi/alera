// An extension of the State calls setState for it.
// ignore_for_file: invalid_use_of_protected_member

part of 'management_room_view.dart';

extension _RoomViewNavigation on _ManagementRoomViewState {
  void _openWanted() {
    final id = widget.memory.takeWantedMessage();
    if (id == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      unawaited(
        id.startsWith(_workLink)
            ? _openWork(id.substring(_workLink.length))
            : _openLink(id),
      );
    });
  }

  static const _workLink = 'work:';

  /// Goes to the newest card of a work, once the messages are there.
  Future<void> _openWork(String assignment) async {
    if (_rooms.messages.isEmpty) {
      final loaded = Completer<void>();
      void look() {
        if (_rooms.messages.isNotEmpty && !loaded.isCompleted) {
          loaded.complete();
        }
      }

      final rooms = _rooms..addListener(look);
      final give = Timer(const Duration(seconds: 10), () {
        if (!loaded.isCompleted) loaded.complete();
      });
      await loaded.future;
      give.cancel();
      rooms.removeListener(look);
    }
    if (!mounted) return;
    final card = _rooms.messages
        .where((message) => message.assignmentId == assignment)
        .lastOrNull;
    if (card != null) await _find(card);
  }

  /// Only other messages are shown. What is being written stays.
  void _filtered() {
    _shown = _rooms.project;
    _workerGone = false;
  }

  /// A Host may stop offering what is open.
  _Panel? get _covered => switch (_panel) {
    _Panel.board when !_rooms.offers('board') => null,
    _Panel.search when !_rooms.offers('search') => null,
    _Panel.agents when !_rooms.offers('followAgents') => null,
    _Panel.relations when !_rooms.showsRelations => null,
    final panel => panel,
  };

  void _show(_Panel? panel) {
    if (panel == _Panel.search && _looked.text.text.isEmpty) {
      // What is shown is where one looks first.
      _looked.project = _rooms.showsAll ? null : _rooms.project;
    }
    _giveUp();
    setState(() => _panel = panel);
    _messages.currentState?.attend();
    if (panel == _Panel.search) _focusSearchAfterFrame();
  }

  void _focusSearchAfterFrame() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _panel == _Panel.search) _looked.focusAndSelectAll();
    });
  }

  void _closeSearch() {
    _show(null);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
  }

  /// Whatever was looked for is no longer wanted.
  void _giveUp() {
    _search++;
    if (_seeking || _unreached) {
      setState(() => _seeking = _unreached = false);
    }
  }

  /// Goes to a message that the Host has just told of and stays there, also
  /// when it is hidden by the filter or very old.
  Future<void> _find(ManagementRoomMessage message) async {
    _show(null);
    final search = _search;
    bool still() => mounted && search == _search;
    setState(() => _seeking = _rooms.message(message.id) == null);
    final there = await _rooms.find(message, still: still);
    if (!still()) return;
    setState(() {
      _seeking = false;
      _unreached = there == false;
    });
    if (there ?? false) _messages.currentState?.stayAt(message.id);
  }

  /// Goes to a message of which only the ID is known.
  Future<void> _openLink(String id) async {
    var found = _rooms.message(id);
    if (found == null) {
      _show(null);
      final search = _search;
      setState(() => _seeking = true);
      try {
        final related = await _rooms.relations(id);
        found = related.where((message) => message.id == id).firstOrNull;
      } catch (_) {
        // It says below that the message could not be shown.
      }
      if (!mounted || search != _search) return;
      if (found == null) {
        setState(() {
          _seeking = false;
          _unreached = true;
        });
        return;
      }
    }
    await _find(found);
  }

  /// Shows a message above the chat, which stays where it is.
  void _peek(String id) => unawaited(
    showManagementRoomPeek(
      context,
      rooms: _rooms,
      memory: widget.memory,
      messageId: id,
      canControl: _mayWrite,
      canDecide: widget.canDecide,
      touch: widget.touch,
      localFiles: widget.localFiles ?? !widget.touch,
      openWorker: widget.openWorker == null
          ? null
          : (item) => unawaited(_openWorker(item)),
      onJump: (id) {
        if (mounted) unawaited(_openLink(id));
      },
      // A message further up is answered in its place.
      reply: (message) {
        if (!_mayWrite || _rooms.message(message.id) == null) {
          return null;
        }
        final target = _replyTarget(message);
        return target == null
            ? null
            : () {
                if (mounted) _reply(message, target);
              };
      },
    ),
  );

  /// Goes to a message, or shows it beside what belongs to it when it is not
  /// in what is shown.
  Future<void> _goTo(String id) async {
    if (_panel != null) _show(null);
    _giveUp();
    final search = _search;
    var target = id;
    final there = await _rooms.reach(target);
    if (!mounted || search != _search) return;
    if (!there) return _showRelations(id);
    final answer = _rooms.message(target);
    final parent = answer?.replyTo;
    if (parent != null) {
      if (_rooms.message(parent) == null) await _rooms.reach(parent);
      if (!mounted || search != _search) return;
      if (managementRoomQuestionForCardAnswer(_rooms.messages, target)?.id ==
          parent) {
        target = parent;
      }
    }
    _messages.currentState?.show(target);
  }

  void _showRelations(String id) {
    if (!_rooms.showsRelations) return;
    // The keyboard would leave no room for them.
    if (widget.touch) _focus.unfocus();
    _related = id;
    _show(_Panel.relations);
  }
}
