import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/foundation.dart' show defaultTargetPlatform, kIsWeb;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_editor_context_card.dart';
import 'management_agent_type_filter.dart';
import 'management_attachments.dart';
import 'management_cache_time.dart';
import 'management_check_settings.dart';
import 'management_close_question.dart';
import 'management_colors.dart';
import 'management_composer_editor.dart';
import 'management_lead_pill.dart';
import 'management_lead_settings.dart';
import 'management_localizations.dart';
import 'management_lead_help.dart';
import 'management_next_message.dart';
import 'management_picture_paste.dart';
import 'management_recall.dart';
import 'management_room_sent.dart';
import 'management_room_agents_panel.dart';
import 'management_message_links.dart';
import 'management_project_filter.dart';
import 'management_room_approval.dart';
import 'management_room_board.dart';
import 'management_peer_orders.dart';
import 'management_room_changes_card.dart';
import 'management_room_commands.dart';
import 'management_room_draft.dart';
import 'management_room_entry.dart';
import 'management_room_files.dart';
import 'management_room_message_menu.dart';
import 'management_room_messages.dart';
import 'management_room_peek.dart';
import 'management_room_pins.dart';
import 'management_room_place.dart';
import 'management_room_relations.dart';
import 'management_room_search.dart';
import 'management_room_search_shortcut_scope.dart';
import 'management_room_question.dart';
import 'management_room_waiting.dart';
import 'management_room_work.dart';
import 'management_room_working.dart';
import 'management_rooms_controller.dart';
import 'management_project_tag.dart';
import 'management_remote_draft.dart';
import 'management_remote_hosts.dart';
import 'management_remote_work_widgets.dart';
import 'management_review_buttons.dart';
import 'management_send_button.dart';
import 'management_suggestions.dart';
import 'management_transcript_line.dart';
import 'management_turn_status.dart';
import 'management_worker_pill.dart';

part 'management_room_view_composer.dart';
part 'management_room_view_entries.dart';
part 'management_room_view_navigation.dart';
part 'management_room_view_offers.dart';
part 'management_room_view_panels.dart';
part 'management_room_view_recipients.dart';
part 'management_room_view_sending.dart';
part 'management_room_view_widget.dart';
part 'management_room_view_work.dart';
part 'management_room_view_work_orders.dart';

class _ManagementRoomViewState extends State<ManagementRoomView>
    implements ManagementRoomComposerEditor {
  final _draft = ManagementRoomDraft();
  late final _files = ManagementRoomFiles(() => widget.memory);
  late final _commands = ManagementRoomCommands(
    ManagementSuggestionModel()..addListener(_redraw),
    () => setState(_offer),
  );
  final _focus = FocusNode();
  final _recall = ManagementRecall();
  final _diffs = ManagementRoomDiffs();
  final _messages = GlobalKey<ManagementRoomMessagesState>();

  /// Kept as it is, so that writing does not draw the messages again.
  Widget? _list;
  String? _shown;
  _Panel? _panel;

  /// The message whose related ones are shown.
  String? _related;

  /// A message is on its way that was not loaded yet.
  bool _seeking = false;
  bool _unreached = false;
  final _looked = ManagementRoomSearchState();
  ManagementRoomTarget? _target;

  /// More Bots that get the message, each on its own.
  List<ManagementRoomTarget> _alsoTo = const [];

  /// The recipient is an Agent that starts with this message.
  bool _starts = false;
  String? _startIn;
  ManagementWorkerChoice _choice = (model: null, effort: null);

  /// The recipient is added to the chat with this message.
  ManagementRoomAgent? _join;

  /// Whether the open Agents are followed, for the suggestions.
  bool _looksForAgents = false;
  String? _expandedTodoId;

  /// The project chosen after a `#`.
  String? _about;

  /// Set when the chosen project is on another computer. Then the message
  /// starts an Agent there, and has no other recipient.
  ManagementRemoteDraft? _remote;

  /// The other computers were asked for the name being written now.
  bool _asked = false;
  ManagementRoomMessage? _replyTo;

  /// The worktree dropped on the composer, for an Agent chosen afterwards.
  String? _dropped;

  List<_Offer> _offered = const [];
  int _selected = 0;
  bool _dismissed = false;

  /// Suggested before the last message was sent, so it is out of date.
  String? _oldSuggestion;
  bool _workerGone = false;

  /// Written in this view. A Terminal it asks for opens here and nowhere else.
  final _sentHere = <String>{};
  int _search = 0;

  /// The Host announces every change. This only catches up with what was
  /// missed, less often where it costs mobile data.
  Timer? _catchUp;

  /// With a Host that promises to tell, catching up waits this long.
  static const _quiet = Duration(minutes: 1);
  late final AppLifecycleListener _lifecycle;

  ManagementRoomsController get _rooms => widget.controller;

  @override
  void initState() {
    super.initState();
    _draft.addListener(_draftChanged);
    _files.addListener(_redraw);
    _rooms.addListener(_changed);
    _rooms.confirmTakenOver = _askTakenOver;
    _rooms.otherComputers = widget.otherComputers;
    final every = Duration(seconds: widget.touch ? 30 : 10);
    var waited = Duration.zero;
    _catchUp = Timer.periodic(every, (_) {
      final state = WidgetsBinding.instance.lifecycleState;
      if (state == null ||
          state == AppLifecycleState.resumed ||
          state == AppLifecycleState.inactive) {
        waited += every;
        if (!_rooms.changesAnnounced || waited >= _quiet) {
          waited = Duration.zero;
          _rooms.refresh();
        }
        if (_remote != null) _rooms.lookForRemoteProjects();
      }
    });
    _lifecycle = AppLifecycleListener(onShow: _rooms.refresh);
    _enter();
    _lookForAgents();
    _openWanted();
  }

  Future<bool> _askTakenOver(
    ManagementPeerOrder order,
    String computer,
  ) async =>
      mounted &&
      await confirmManagementTakenOver(
        context,
        order,
        computer,
        touch: widget.touch,
      );

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _offerLead();
  }

  @override
  void didUpdateWidget(ManagementRoomView old) {
    widget.controller.otherComputers = widget.otherComputers;
    super.didUpdateWidget(old);
    if (old.request != widget.request) _openWanted();
    if (old.canControl != widget.canControl ||
        old.canDecide != widget.canDecide ||
        old.touch != widget.touch ||
        (old.onOpenChat == null) != (widget.onOpenChat == null) ||
        (old.openWorker == null) != (widget.openWorker == null) ||
        (old.openReview == null) != (widget.openReview == null) ||
        !identical(old.controller, widget.controller)) {
      _list = null;
    }
    if (identical(old.controller, widget.controller)) return;
    old.controller.removeListener(_changed);
    if (old.controller.confirmTakenOver == _askTakenOver) {
      old.controller.confirmTakenOver = null;
    }
    _forgetAgents(old.controller);
    _rooms.addListener(_changed);
    _rooms.confirmTakenOver = _askTakenOver;
    _rooms.otherComputers = widget.otherComputers;
    _enter();
    _lookForAgents();
    _offerLead();
  }

  @override
  void dispose() {
    if (_rooms.confirmTakenOver == _askTakenOver) {
      _rooms.confirmTakenOver = null;
    }
    _rooms.removeListener(_changed);
    _forgetAgents(_rooms);
    _catchUp?.cancel();
    _lifecycle.dispose();
    _draft.dispose();
    _files.dispose();
    _commands.dispose();
    _looked.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _redraw() => setState(() {});

  bool get _takesFiles => widget.canControl && _rooms.offers('attachments');

  @override
  bool get editable => widget.canControl && !widget.touch;

  @override
  void edit(TextEditingValue Function(TextEditingValue draft) change) {
    if (!editable) return;
    _draft.value = change(_draft.value);
    _focus.requestFocus();
  }

  @override
  bool get attachable => editable && _takesFiles;

  @override
  void attach(List<ManagementAttachment> files) {
    if (!mounted || !_takesFiles) return;
    _files.add(files);
    if (!widget.touch) _focus.requestFocus();
  }

  @override
  String? placeHint(ManagementRoomPlace place) => switch (_choiceOf(place)) {
    final choice? => managementText(context, choice.hint, {
      'name': choice.name,
    }),
    null => null,
  };

  @override
  void choosePlace(ManagementRoomPlace place) {
    final choice = _choiceOf(place);
    if (choice == null) return;
    if (choice.target case final target?) {
      _take(_Offer(target: target));
    } else if (choice.project case final project?) {
      final target = (bot: false, id: project.projectId, name: project.name);
      _take(_Offer(target: target, project: true));
      _dropped = place.workspaceId;
      if (choice.startIn case final worktree?) {
        setState(() {
          _startIn = worktree;
          _about = null;
        });
      }
    }
    _focus.requestFocus();
  }

  void _enter() {
    _shown = _rooms.project;
    _rooms.keepOutgoing(widget.memory.roomOutgoing);
    // It may have missed something while nobody looked.
    if (_rooms.loaded) _rooms.refresh();
    final text = widget.memory.roomDraft;
    if (_draft.tag != null) {
      _clearRecipient();
      _draft.unaddress();
    }
    _draft.value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    );
    if (!widget.touch && widget.canControl) _focus.requestFocus();
  }

  void _changed() {
    if (!mounted) return;
    if (_rooms.project != _shown) _filtered();
    _lookForAgents();
    _offer();
    setState(() {});
    _offerLead();
    _openAskedTerminal();
  }

  void _openSearch() {
    if (_panel != _Panel.search) {
      _show(_Panel.search);
      return;
    }
    _focusSearchAfterFrame();
  }

  KeyEventResult _mobileAndWebRoomSearchKey(FocusNode _, KeyEvent event) {
    if ((!kIsWeb && !widget.touch) ||
        event is! KeyDownEvent ||
        event.logicalKey != LogicalKeyboardKey.keyF ||
        !(HardwareKeyboard.instance.isControlPressed ||
            HardwareKeyboard.instance.isMetaPressed)) {
      return KeyEventResult.ignored;
    }
    _openSearch();
    return KeyEventResult.handled;
  }

  void _draftChanged() {
    if (_draft.takeLost()) _tagDeleted();
    // Whoever comes back to the draft writes to the lead again.
    widget.memory.roomDraft = _draft.untagged;
    _dismissed = false;
    setState(_offer);
  }

  void _agentsChanged() {
    if (mounted) setState(_offer);
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final messages = _rooms.messages;
    final busy = _busy(messages);
    final reports = _reports();
    final questions = _questions();
    final approvals = _approvals();
    final otherRunning = _otherRunning();
    final panel = switch (_covered) {
      _Panel.board => ManagementRoomBoard(
        rooms: _rooms,
        touch: widget.touch,
        work: _work,
        agentIcon: widget.agentIcon,
        canonicalAgentId: widget.canonicalAgentId,
        agentDisplayName: widget.agentDisplayName,
        agentTypeFilter: widget.agentTypeFilter,
        onClose: () => _show(null),
      ),
      _Panel.search => ManagementRoomSearch(
        rooms: _rooms,
        state: _looked,
        touch: widget.touch,
        onOpen: (message) => unawaited(_find(message)),
        onClose: _closeSearch,
      ),
      _Panel.relations => ManagementRoomRelations(
        key: ValueKey('management-relations-$_related'),
        rooms: _rooms,
        messageId: _related!,
        touch: widget.touch,
        onOpen: (message) => unawaited(_find(message)),
        onClose: () => _show(null),
      ),
      _Panel.agents => ManagementRoomAgentsPanel(
        agents: _rooms.openAgents,
        touch: widget.touch,
        canControl: widget.canControl,
        project: _rooms.showsAll ? null : _rooms.project,
        worktree: _rooms.worktree,
        agentIcon: widget.agentIcon,
        onClose: () => _show(null),
      ),
      null => null,
    };
    final pins = _rooms.pins;
    final problem = _workerGone
        ? 'The Terminal of this worker is gone.'
        : _unreached
        ? 'The message could not be shown. Try again.'
        : _files.problem ?? _rooms.error;
    final view = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _header(context),
        if (_seeking) _progress(context),
        if (pins.isNotEmpty && panel == null)
          ManagementRoomPins(
            pins: pins,
            touch: widget.touch,
            onOpen: (pin) => unawaited(_goTo(pin.id)),
            onUnpin: widget.canControl
                ? (pin) => unawaited(_rooms.pin(pin.id, pinned: false))
                : null,
          ),
        Expanded(
          child: ManagementRoomArea(
            approval: _approval(),
            children: [
              // They stay where they were read.
              Visibility(
                visible: panel == null,
                maintainState: true,
                child: _list ??= ManagementRoomMessages(
                  key: _messages,
                  controller: _rooms,
                  places: widget.memory.places,
                  covered: () => _covered != null,
                  touch: widget.touch,
                  builder: _entry,
                ),
              ),
              ?panel,
            ],
          ),
        ),
        if (busy.isNotEmpty ||
            reports.isNotEmpty ||
            questions.isNotEmpty ||
            approvals.isNotEmpty ||
            otherRunning.isNotEmpty ||
            _rooms.todos.isNotEmpty)
          ManagementRoomWorking(
            questions: questions,
            approvals: approvals,
            busy: busy,
            reports: reports,
            otherAgentsSection: otherRunning.isEmpty
                ? null
                : ManagementRoomOtherAgentsSection(
                    agents: _rooms.openAgents,
                    items: otherRunning,
                    touch: widget.touch,
                    canControl: widget.canControl,
                    agentIcon: widget.agentIcon,
                  ),
            hasOtherAgents: otherRunning.isNotEmpty,
            leadTodoCount: _rooms.todos.length,
            leadTodoDone: _rooms.todos
                .where((todo) => todo.status == .completed)
                .length,
            leadTodoRows: _rooms.todos.isEmpty ? null : _todoRows(context),
            askLead: widget.canControl
                ? (item) => unawaited(_rooms.finish(item))
                : null,
            isAsking: _rooms.isAccepting,
            touch: widget.touch,
            openBoard: _covered != _Panel.board && _rooms.offers('board')
                ? () => _show(_Panel.board)
                : null,
          ),
        if (_rooms.leftBehind case (:final name, :final closing))
          Padding(
            key: const Key('management-room-left-behind'),
            padding: const EdgeInsets.only(left: 12),
            child: Row(
              children: [
                Expanded(
                  child: ManagementText(
                    closing.unsure
                        ? '{name} was closed. Git could not tell whether its worktree has uncommitted changes.'
                        : '{name} was closed. Files with uncommitted changes in its worktree: {count}. They stay as they are.',
                    values: {'name': name, 'count': closing.changes},
                    style: theme.textTheme.bodySmall,
                  ),
                ),
                IconButton(
                  onPressed: _rooms.forgetLeftBehind,
                  tooltip: managementText(context, 'Dismiss warning'),
                  icon: const Icon(Icons.close, size: 16),
                ),
              ],
            ),
          ),
        // A list or a search needs the room on a small screen.
        if (problem != null &&
            problem == _rooms.error &&
            _rooms.lacksAgent &&
            _covered == null)
          ManagementLeadHelp(
            message: problem,
            problems: _rooms.leadProblems,
            touch: widget.touch,
            check: _rooms.leadCheck,
            onCheck: widget.canControl ? _checkLead : null,
            onRun: widget.canControl ? widget.runCommand : null,
          )
        else if (problem != null)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
            child: ManagementText(
              problem,
              style: TextStyle(color: theme.colorScheme.error),
            ),
          )
        else if (_rooms.stillTrying)
          Padding(
            key: const Key('management-room-still-trying'),
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
            child: ManagementText(
              'The Host is taking long to answer. Still trying…',
              style: theme.textTheme.bodySmall,
            ),
          ),
        if (widget.canControl)
          // Without a key, a line that appears above would take its place and
          // the text field would start anew.
          KeyedSubtree(
            key: const Key('management-room-composer'),
            child:
                widget.composerBuilder?.call(
                  context,
                  this,
                  _composer(context),
                ) ??
                _composer(context),
          ),
      ],
    );
    final linked = Focus(
      canRequestFocus: false,
      onKeyEvent: _mobileAndWebRoomSearchKey,
      child: ManagementRoomSearchShortcutScope(
        onFind: _openSearch,
        child: ManagementMessageLinks(onOpen: _peek, child: view),
      ),
    );
    if (!widget.touch) return linked;
    final onScreen =
        Visibility.of(context) && TickerMode.valuesOf(context).enabled;
    // The way back of the phone leads to the messages first.
    return PopScope(
      canPop: panel == null || !onScreen,
      onPopInvokedWithResult: (popped, _) {
        if (!popped && _covered != null) _show(null);
      },
      child: linked,
    );
  }

  /// Messages to Agents that show in full.
  final _opened = <String>{};

  /// The model and the thinking level of the Agent chosen there, where both
  /// computers can take them.
  Widget? _remoteModel() {
    final remote = _remote;
    final agent = remote?.profile(_remoteHost);
    if (remote == null ||
        agent == null ||
        !_rooms.choosesModelOn(remote.runtimeId)) {
      return null;
    }
    return ManagementWorkerPill.elsewhere(
      agentType: agent.agentType,
      choice: _choice,
      touch: widget.touch,
      agentIcon: widget.agentIcon,
      load: () => _rooms.client.remoteAgentModels(
        runtimeId: remote.runtimeId,
        profileId: agent.id,
      ),
      onChosen: widget.canControl
          ? (choice) => setState(() => _choice = choice)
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
        _choice = (model: null, effort: null);
      }
      _remote = next;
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
    final target = _target;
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
    final remote = _remote;
    // A phone shows where it goes in full, on lines of its own.
    final apartOnPhone = widget.touch && remote != null;
    final tellsWho =
        !widget.touch ||
        remote != null ||
        name == null ||
        _starts ||
        _join != null ||
        untagged;
    final tells = tellsWho || _about != null;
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
        if (_about != null) ?_projectChoice(context),
        const Spacer(),
      ] else
        Expanded(
          child: _alsoTo.isNotEmpty
              ? _severalBots(context)
              : Text(
                  name == null
                      ? managementText(context, 'Note: nobody is asked to act')
                      : managementText(
                          context,
                          _starts
                              ? 'New: {name}'
                              : _join != null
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
      if (_starts) _worktreeChoice(context),
      if (_alsoTo.isNotEmpty && !widget.touch) const SizedBox(width: 8),
      if (remote == null && tellsWho && (_startWorktree == null || !_starts))
        ?_projectChoice(context),
      if (_alsoTo.isEmpty &&
          (widget.touch
              ? untagged
              : target != null || _replyTo != null || remote != null))
        _removeButton(context),
    ];
    // These give way, so the send button always stays in reach.
    final answers = [
      if (starting != null)
        Flexible(
          child: ManagementWorkerPill(
            agent: starting,
            choice: _choice,
            touch: widget.touch,
            agentIcon: widget.agentIcon,
            load: () => _rooms.client.roomAgentModels(starting.id),
            onChosen: widget.canControl
                ? (choice) => setState(() => _choice = choice)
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
        onPressed: stop ?? (_empty || !_canStart ? null : _send),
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
