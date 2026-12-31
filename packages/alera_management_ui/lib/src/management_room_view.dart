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
import 'management_chat_composer.dart';
import 'management_close_question.dart';
import 'management_colors.dart';
import 'management_composer_editor.dart';
import 'management_lead_pill.dart';
import 'management_lead_settings.dart';
import 'management_link_scope.dart';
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

/// Someone to write to, or a project to write about. A new Agent has the ID of
/// its profile, and one that is not in the chat yet that of its tab.
class _Offer {
  const _Offer({
    required this.target,
    this.starts = false,
    this.project = false,
    this.join,
    this.remote,
    this.closed,
  });
  final ManagementRoomTarget target;
  final bool starts;
  final bool project;
  final ManagementRoomAgent? join;

  /// What it makes of a task for another computer.
  final ManagementRemoteDraft? remote;

  /// Why it cannot be chosen now.
  final String? closed;
}

/// What takes the place of the messages.
enum _Panel { board, search, agents, relations }

/// The group chat: everything that is said and done, or only what is about
/// one project.
class ManagementRoomView extends StatefulWidget {
  const ManagementRoomView({
    super.key,
    required this.controller,
    required this.memory,
    this.request,
    this.canControl = true,
    this.mayWrite,
    this.offline = false,
    this.otherComputers = true,
    this.canDecide = true,
    this.touch = false,
    this.localFiles,
    this.titled = false,
    this.onOpenChat,
    this.openWorker,
    this.openReview,
    this.agentIcon,
    this.canonicalAgentId,
    this.agentDisplayName,
    this.agentTypeFilter,
    this.pickFiles,
    this.pastedFiles,
    this.hasPastedFiles,
    this.composerBuilder,
    this.runCommand,
    this.searchShortcutLabel,
  });
  final ManagementRoomsController controller;

  /// Keeps the unsent text while the view is closed.
  final ManagementSessionMemory memory;

  /// Another one says that someone was led here, maybe to a message that
  /// [memory] knows.
  final Object? request;
  final bool canControl;

  /// Whether this person may write, also while [canControl] is false because
  /// the Host is unreachable. Null where the two are the same.
  final bool? mayWrite;

  /// Says beside the composer why nothing can be sent.
  final bool offline;

  /// Whether work can be given to another computer here, and work of another
  /// one taken over.
  final bool otherComputers;

  /// Whether this is the computer. A phone decides only what the Host offers.
  final bool canDecide;
  final bool touch;

  /// Whether the path of an attachment is one of this device. Null: only
  /// without [touch].
  final bool? localFiles;

  /// Whether the header names the group chat.
  final bool titled;

  /// Shows the chat in which a Bot answers.
  final ValueChanged<String>? onOpenChat;
  final Future<bool> Function(ManagementAssignment worker)? openWorker;
  final ManagementReviewOpener? openReview;
  final Widget Function(String provider, double size)? agentIcon;
  final String Function(String agentType)? canonicalAgentId;
  final String Function(String agentType)? agentDisplayName;
  final AgentTypeFilterController? agentTypeFilter;
  final Future<List<ManagementAttachment>> Function()? pickFiles;
  final Future<List<ManagementAttachment>> Function()? pastedFiles;

  /// As in the platform of the chat.
  final Future<bool> Function()? hasPastedFiles;
  final ManagementComposerBuilder? composerBuilder;

  /// As in the platform of the chat.
  final Future<void> Function(
    BuildContext context,
    String title,
    String command,
  )?
  runCommand;
  final String? searchShortcutLabel;

  @override
  State<ManagementRoomView> createState() => _ManagementRoomViewState();
}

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

  /// Work on another computer is asked about first, and again when the Host
  /// says that it was taken over.
  Future<void> _stopWork(ManagementAssignment item) async {
    final remote = item.remote;
    if (remote != null &&
        !await confirmManagementPeerOrder(
          context,
          title: 'Stop Work on {name}?',
          lines: const ['The Agent working on it there is stopped.'],
          action: 'Stop',
          values: {'name': remote.hostName},
          touch: widget.touch,
        )) {
      return;
    }
    await _rooms.stop(item);
  }

  Future<void> _takeBack(ManagementAssignment item) async {
    final name = item.remote!.hostName;
    if (await confirmManagementPeerOrder(
      context,
      title: 'Take Back From {name}?',
      lines: const [
        '{name} is no longer in charge. Whoever gave the work out is in charge again.',
      ],
      action: 'Take Back',
      values: {'name': name},
      touch: widget.touch,
    )) {
      await _rooms.takeBackRemote(item);
    }
  }

  Future<void> _takeOver(ManagementAssignment item) async {
    if (await confirmManagementPeerOrder(
      context,
      title: 'Take Over This Work?',
      lines: const [
        'You take charge here. The lead on {name} can no longer give it orders until you hand it back.',
      ],
      action: 'Take Over',
      values: {'name': item.from ?? ''},
      touch: widget.touch,
    )) {
      await _rooms.takeOverPeer(item);
    }
  }

  Future<void> _askLeadToJoin(ManagementAssignment item) async {
    if (await confirmManagementPeerOrder(
      context,
      title: 'Ask the Lead to Join?',
      lines: const [
        'The lead on this computer checks this work until you accept it or hand it back. The lead on {name} only sees how it goes.',
      ],
      action: 'Ask to Join',
      values: {'name': item.from ?? ''},
      touch: widget.touch,
    )) {
      await _rooms.askLeadForPeer(item);
    }
  }

  void _openWanted() {
    final id = widget.memory.takeWantedMessage();
    if (id == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) unawaited(_openLink(id));
    });
  }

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
        old.mayWrite != widget.mayWrite ||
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

  /// What stays on screen while the Host is unreachable.
  bool get _mayWrite => widget.mayWrite ?? widget.canControl;

  bool get _takesFiles => _mayWrite && _rooms.offers('attachments');

  @override
  bool get editable => _mayWrite && !widget.touch;

  @override
  void edit(TextEditingValue Function(TextEditingValue draft) change) {
    if (!editable) return;
    _draft.value = change(_draft.value);
    _focus.requestFocus();
  }

  @override
  bool get attachable => editable && widget.canControl && _takesFiles;

  @override
  void attach(List<ManagementAttachment> files) {
    if (!mounted || !widget.canControl || !_takesFiles) return;
    _files.add(files);
    if (!widget.touch) _focus.requestFocus();
  }

  ManagementRoomPlaceChoice? _choiceOf(ManagementRoomPlace place) => editable
      ? managementRoomPlaceChoice(
          _rooms,
          place,
          target: _target,
          starts: _starts,
        )
      : null;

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

  /// A Host may stop taking files, such as after a change to an older one.
  bool get _empty =>
      _draft.untagged.trim().isEmpty && (!_takesFiles || _files.items.isEmpty);

  void _enter() {
    _shown = _rooms.project;
    _rooms.keepOutgoing(
      widget.memory.roomOutgoing,
      answers: widget.memory.roomAnswers,
      kept: widget.memory.saveWaiting,
      ready: widget.memory.waitingReady,
    );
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
    if (!widget.touch && _mayWrite) _focus.requestFocus();
  }

  /// Only other messages are shown. What is being written stays.
  void _filtered() {
    _shown = _rooms.project;
    _workerGone = false;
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

  /// Whether a new Agent has everything it needs to start.
  bool get _canStart => switch (_remote) {
    final remote? =>
      _remoteProblem == null && remote.start(_remoteHost) != null,
    null => !_starts || _startWorktree != null,
  };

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

  void _changed() {
    if (!mounted) return;
    if (_rooms.project != _shown) _filtered();
    _lookForAgents();
    _offer();
    setState(() {});
    _offerLead();
    _openAskedTerminal();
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

  void _openSearch() {
    if (_panel != _Panel.search) {
      _show(_Panel.search);
      return;
    }
    _focusSearchAfterFrame();
  }

  void _closeSearch() {
    _show(null);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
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
    ],
  ];

  /// Kept up to date from the first time somebody is named.
  void _lookForAgents() {
    if (_looksForAgents || !_rooms.offers('followAgents')) return;
    _looksForAgents = true;
    _rooms.openAgents.addListener(_agentsChanged);
  }

  void _agentsChanged() {
    if (mounted) setState(_offer);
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
      (!widget.touch || _draft.tag != null) &&
      _recipients.length < _maxBots;

  void _take(_Offer offer) => setState(() {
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
    if (!joins) {
      _take(offer);
    } else if (!known) {
      setState(() {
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
    final paths = toWorker && _takesFiles && _files.items.isNotEmpty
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
      attachments: _takesFiles ? _files.items : const [],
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
    });
    _giveUp();
    _messages.currentState?.toEnd();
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

  /// Ends the answer of a Bot, where the Host can do it.
  VoidCallback? _stopOf(String bot) =>
      widget.canControl && _rooms.offers('stopAnswer')
      ? () => unawaited(_rooms.stopAnswer(bot))
      : null;

  /// What the send button does while the lead writes and nothing else is
  /// written.
  VoidCallback? get _stopLead {
    final lead = _rooms.lead;
    return lead != null && lead.works && _leadAnswers && _empty
        ? _stopOf(lead.id)
        : null;
  }

  /// Leads to the chat a Bot answers the group chat in.
  VoidCallback? _chatOf(String bot) => switch (_rooms.chatOf('', bot)) {
    final chat? when widget.onOpenChat != null => () => widget.onOpenChat!(
      chat,
    ),
    _ => null,
  };

  /// Everyone who works on something, the lead first.
  List<ManagementRoomWork> _busy(List<ManagementRoomMessage> messages) {
    final lead = _rooms.lead;
    final bots = <String, (String, String)>{
      if (lead != null && lead.works) lead.id: (lead.name, ''),
      for (final message in messages)
        for (final sent in message.sent)
          if (sent.delivery == ManagementRoomDelivery.answering &&
              sent.problem == null &&
              sent.target.bot)
            sent.target.id: (
              sent.target.name,
              message.text.trim().split('\n').first,
            ),
    };
    // Named by the Host among those that wait.
    final asking = {for (final bot in _rooms.waiting) bot.botId};
    return [
      for (final MapEntry(key: id, value: (name, title)) in bots.entries)
        if (!asking.contains(id))
          ManagementRoomWork.bot(
            name: name,
            title: title,
            asks: lead?.id == id ? lead?.approval?.title : null,
            cache: lead?.id == id ? lead?.cache : null,
            actions: (
              stop: _stopOf(id),
              close: null,
              reopen: null,
              check: null,
              open: _chatOf(id),
            ),
          ),
      for (final worker in _rooms.workers)
        if (worker.activity == ManagementWorkerActivity.working ||
            worker.activity == ManagementWorkerActivity.waiting ||
            worker.approval != null)
          _work(worker),
    ];
  }

  Future<bool> _answer(
    ManagementRoomMessage message,
    List<List<int>> choices,
    List<String?> own,
  ) async {
    final sent = await _rooms.answer(message, choices, own);
    if (sent) widget.memory.forgetRoomChoices(message.id);
    return sent;
  }

  /// What Bots and Agents asked. The card in the list has the same choices as
  /// the one in the chat.
  List<ManagementRoomWaitingQuestion> _questions() => [
    for (final message in _rooms.questions)
      (
        message: message,
        place: _place(
          message.projectId,
          _rooms.worker(message.assignmentId)?.workspaceName ?? '',
        ),
        open: () => unawaited(_goTo(message.id)),
        card: _mayWrite
            ? (context) => ManagementRoomQuestionCard(
                key: ValueKey('management-waiting-card-${message.id}'),
                asked: message.question!,
                choices: widget.memory.roomChoices(
                  message.id,
                  message.question!.items.length,
                ),
                ownAnswers: _rooms.offers('ownAnswers'),
                touch: widget.touch,
                waiting: _rooms.answerWaits(message.id),
                onCancelWaiting: () => _rooms.cancelAnswer(message.id),
                onAnswer: (choices, own) => _answer(message, choices, own),
                onResolveBotCreation: message.question!.botCreation == null
                    ? null
                    : (approved) =>
                          _rooms.resolveBotCreation(message, approved),
                onDismiss:
                    message.question!.botCreation == null &&
                        _rooms.canDismiss(message)
                    ? (text) => _rooms.dismiss(message, text)
                    : null,
              )
            : null,
      ),
  ];

  List<ManagementRoomWaitingApproval> _approvals() => [
    for (final bot in _rooms.waiting)
      (
        bot: bot,
        open: widget.onOpenChat == null
            ? null
            : () => widget.onOpenChat!(bot.chatId),
      ),
  ];

  /// Finished work that somebody still checks. Each leads to its card.
  List<ManagementRoomReport> _reports() => [
    for (final item in _rooms.reported)
      if (_rooms.reportOf(item) case final message?)
        (
          item: item,
          place: _place(item.projectId, item.workspaceName),
          open: () => unawaited(_goTo(message)),
        ),
  ];

  /// Running Agents that are not in the chat yet for the current filter.
  List<ManagementRoomAgent> _otherRunning() {
    if (!_rooms.offers('followAgents')) return const [];
    final project = _rooms.showsAll ? null : _rooms.project;
    final worktree = _rooms.worktree;
    return [
      for (final agent
          in _rooms.openAgents.items ?? const <ManagementRoomAgent>[])
        if (!agent.inChat &&
            !agent.closed &&
            (agent.state == ManagementWorkerActivity.working ||
                agent.state == ManagementWorkerActivity.waiting) &&
            (project == null || agent.projectId == project) &&
            (worktree == null || agent.workspaceId == worktree))
          agent,
    ];
  }

  /// A worker with what can be done with it, in the list and on the board.
  ManagementRoomWork _work(ManagementAssignment item) {
    final decide = _mayWrite && widget.canDecide && !_rooms.isChanging(item.id);
    return ManagementRoomWork.worker(item, (
      // A Bot has no Terminal to close, so its work can be stopped here.
      stop:
          (item.workerBotId != null || item.remote?.stopping == false) &&
              item.state.active &&
              _mayWrite &&
              (widget.canDecide || _rooms.offers('stopWork'))
          ? () => unawaited(_stopWork(item))
          : null,
      close: decide && item.canClose && _rooms.offers('close')
          ? () => unawaited(_closeWorker(item))
          : null,
      reopen: decide && item.canReopen && _rooms.offers('reopen')
          ? () => unawaited(_rooms.reopen(item))
          : null,
      check: _checkOf(item),
      open: item.remote != null
          ? () => unawaited(showManagementRemotePlace(context, item))
          : item.workerBotId != null
          ? _chatOf(item.workerBotId!)
          : item.tabId == null ||
                item.canReopen ||
                item.state == ManagementAssignmentState.lost ||
                widget.openWorker == null
          ? null
          : () => unawaited(_openWorker(item)),
    ), place: _place(item.projectId, item.workspaceName));
  }

  /// Asks the other computer now. Only this computer reaches it.
  VoidCallback? _checkOf(ManagementAssignment? item) =>
      item?.remote?.canCheck == true && _mayWrite && !_rooms.client.isRemote
      ? () => unawaited(_rooms.checkRemote(item!))
      : null;

  Future<void> _closeWorker(ManagementAssignment item) async {
    final answer = await _rooms.close(item);
    if (answer == null || answer.closed || !mounted) return;
    if (await confirmManagementRoomClosing(context, item.profileName, answer)) {
      await _rooms.close(item, confirmed: true);
    }
  }

  /// The work a message asked another computer for, while nobody knows whether
  /// it arrived. The work has the ID of the message.
  ManagementAssignment? _sentTo(ManagementRoomMessage message) =>
      managementIsRemoteProject(message.projectId) &&
          message.delivery == ManagementRoomDelivery.uncertain
      ? _rooms.worker(message.id)
      : null;

  void _openChecks() =>
      unawaited(showManagementCheckSettings(context, rooms: _rooms));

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

  static bool _mine(ManagementRoomMessage message) =>
      message.author == ManagementRoomAuthor.user;

  Future<void> _openWorker(ManagementAssignment item) async {
    final opened = await widget.openWorker!(item);
    if (mounted) setState(() => _workerGone = !opened);
  }

  /// Whoever went on to something else keeps the button instead.
  void _openAskedTerminal() {
    if (_sentHere.isEmpty || widget.openWorker == null) return;
    final asked = _rooms.messages.reversed
        .where(
          (message) =>
              message.terminal != null && _sentHere.contains(message.replyTo),
        )
        .firstOrNull;
    if (asked == null) return;
    _sentHere.remove(asked.replyTo);
    final state = WidgetsBinding.instance.lifecycleState;
    if (_draft.text.trim().isEmpty &&
        _files.items.isEmpty &&
        _panel == null &&
        (widget.touch || _focus.hasFocus) &&
        (state == null || state == AppLifecycleState.resumed) &&
        (ModalRoute.of(context)?.isCurrent ?? true)) {
      unawaited(_openWorker(asked.terminal!));
    }
  }

  /// On the newest card of a work, on one that lists changes, and where a Bot
  /// offers it.
  Widget? _review(ManagementRoomMessage message, bool newest) {
    final open = widget.openReview;
    if (open == null || !_rooms.offers('review')) return null;
    if (!newest && message.changes == null && message.shows == null) {
      return null;
    }
    final target = ManagementReviewTarget.of(
      message,
      _rooms.worker(message.assignmentId),
    );
    return target == null
        ? null
        : ManagementReviewButtons(
            target: target,
            onOpen: open,
            touch: widget.touch,
          );
  }

  ManagementRoomEntryActions _actions(
    ManagementRoomMessage message,
    bool newest,
    bool report,
    bool belowReport,
  ) {
    final control = _mayWrite;
    final worker = _rooms.worker(message.assignmentId);
    final state = worker?.state;
    final told = message.target?.bot == false
        ? _rooms.worker(message.target!.id)
        : null;
    final remote = managementIsRemoteProject(message.projectId);
    // Work on another computer is what a further message is written to.
    final there = remote
        ? _rooms.worker(message.assignmentId ?? message.target?.id)
        : null;
    final further = _rooms.isFurtherRemoteMessage(message);
    // The buttons of the newest card of work between two computers.
    final between = control && newest ? worker : null;
    final peer = widget.otherComputers ? between?.peerControl : null;
    VoidCallback? open(ManagementAssignment? item) => item?.remote != null
        ? () => unawaited(showManagementRemotePlace(context, item!))
        : item?.workerBotId != null
        ? _chatOf(item!.workerBotId!)
        : item?.tabId == null ||
              item!.state == ManagementAssignmentState.lost ||
              widget.openWorker == null
        ? null
        : () => unawaited(_openWorker(item));
    final target = message.target;
    final chat = target != null && target.bot
        ? _rooms.chatOf(message.projectId, target.id)
        : null;
    final stuck =
        message.problem != null &&
        const {
          ManagementRoomDelivery.queued,
          ManagementRoomDelivery.answering,
          ManagementRoomDelivery.interrupted,
        }.contains(message.delivery);
    final outgoing = _rooms.isOutgoing(message);
    // Nothing can refer to what the Host does not have.
    // Work on another computer takes further messages only while the Host
    // says so, which an older one never does.
    final answers = !control || outgoing
        ? null
        : !remote
        ? _replyTarget(message)
        : there?.remote != null && _rooms.isReachable(there!.id)
        ? (bot: false, id: there.id, name: there.profileName)
        : null;
    final held = message.held;
    final takesBack = control && _takesBack(message);
    return (
      checks: control && message.wakes != null && _rooms.wakesADay != null
          ? _openChecks
          : null,
      undo: control && held ? () => unawaited(_undo(message)) : null,
      // Later it is in the menu only, where nobody presses it by mistake.
      takeBack:
          takesBack &&
              message.isAny(const {
                ManagementRoomDelivery.answering,
                ManagementRoomDelivery.delivered,
              })
          ? () => unawaited(_rooms.takeBack(message))
          : null,
      reply: answers == null ? null : () => _reply(message, answers),
      sendNow:
          control &&
              !held &&
              message.delivery == ManagementRoomDelivery.queued &&
              target != null &&
              !target.bot &&
              // A Bot reads it after what it does now.
              told?.workerBotId == null &&
              told?.activity != ManagementWorkerActivity.waiting
          ? () => unawaited(_rooms.sendNow(message))
          : null,
      cancel: control && message.outbound.state == 'waiting'
          ? () => _rooms.discard(message)
          : control &&
                !held &&
                (message.isAny(const {ManagementRoomDelivery.queued}) ||
                    // Its files are still on their way.
                    further &&
                        message.isAny(const {ManagementRoomDelivery.sending}) &&
                        (there?.remote?.files.any(
                              (file) =>
                                  file.active && file.messageId == message.id,
                            ) ??
                            false))
          ? () => unawaited(_rooms.cancel(message))
          : null,
      retry:
          control &&
              message.outbound.canRetry &&
              (outgoing ||
                  target?.bot != false ||
                  _rooms.isReachable(target?.id))
          ? () => unawaited(_rooms.retry(message))
          : null,
      again: control && message.outbound.state == 'waiting'
          ? () => _editWaiting(message.id)
          : control &&
                !further &&
                message.from == null &&
                _mine(message) &&
                message.delivery == ManagementRoomDelivery.failed &&
                _rooms.peers.isNotEmpty &&
                (_rooms.remoteTask(message.id) != null ||
                    _rooms.worker(message.id)?.remote != null)
          ? () => unawaited(_sendElsewhereAgain(message))
          : null,
      discard: message.outbound.state == 'notAllowed' && outgoing
          ? () => _rooms.discard(message)
          : control &&
                outgoing &&
                message.delivery == ManagementRoomDelivery.failed
          ? () => _rooms.discard(message)
          : null,
      openChat: stuck && chat != null && widget.onOpenChat != null
          ? () => widget.onOpenChat!(chat)
          : null,
      openWorker: open(worker ?? told ?? message.terminal),
      offersWorker:
          newest || message.terminal != null || _mine(message) && told != null,
      accept:
          control &&
              report &&
              // A report can be there before its work was read.
              worker != null &&
              _rooms.canFinish(worker, decides: widget.canDecide)
          ? () => unawaited(_rooms.finish(worker))
          : null,
      stop:
          control &&
              newest &&
              worker?.remote?.stopping != true &&
              (widget.canDecide || _rooms.offers('stopWork')) &&
              ((state?.active ?? false) ||
                  (worker?.remote?.hasPendingFiles ?? false))
          ? () => unawaited(_stopWork(worker!))
          : null,
      check: control && !outgoing && remote
          ? _checkOf(newest ? worker : _sentTo(message))
          : null,
      showProject: () => _rooms.open(message.projectId),
      reclaim: between?.remote?.canTakeBack ?? false
          ? () => unawaited(_takeBack(between!))
          : null,
      takeOver: peer?.canTakeOver ?? false
          ? () => unawaited(_takeOver(between!))
          : null,
      handBack: peer?.canHandBack ?? false
          ? () => unawaited(_rooms.handBackPeer(between!))
          : null,
      askLead:
          peer != null &&
              peer.owner != ManagementPeerOwner.hostLead &&
              (peer.canTakeOver || peer.canHandBack)
          ? () => unawaited(_askLeadToJoin(between!))
          : null,
      answer: control ? (choices, own) => _answer(message, choices, own) : null,
      resolveBotCreation: control && message.question?.botCreation != null
          ? (approved) => _rooms.resolveBotCreation(message, approved)
          : null,
      dismiss:
          control &&
              message.question?.botCreation == null &&
              _rooms.canDismiss(message)
          ? (text) => _rooms.dismiss(message, text)
          : null,
      showQuoted: switch (message.replyTo) {
        final id? when _rooms.message(id) != null || _rooms.showsRelations =>
          () => unawaited(_goTo(id)),
        _ => null,
      },
      showAlso: _rooms.showsRelations ? (id) => unawaited(_goTo(id)) : null,
      showReport: switch (_rooms.acceptedReport(message)) {
        final id? when !belowReport => () => unawaited(_openLink(id)),
        _ => null,
      },
    );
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
        canControl: _mayWrite,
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
            onUnpin: _mayWrite
                ? (pin) {
                    if (widget.canControl) {
                      unawaited(_rooms.pin(pin.id, pinned: false));
                    }
                  }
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
                    canControl: _mayWrite,
                    agentIcon: widget.agentIcon,
                  ),
            hasOtherAgents: otherRunning.isNotEmpty,
            leadTodoCount: _rooms.todos.length,
            leadTodoDone: _rooms.todos
                .where((todo) => todo.status == .completed)
                .length,
            leadTodoRows: _rooms.todos.isEmpty ? null : _todoRows(context),
            askLead: _mayWrite
                ? (item) {
                    if (widget.canControl) unawaited(_rooms.finish(item));
                  }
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
        if (_rooms.answerNotice case final notice?)
          Padding(
            key: const Key('management-room-answer-notice'),
            padding: const EdgeInsets.only(left: 12, right: 4),
            child: Row(
              children: [
                Expanded(
                  child: ManagementText(
                    notice,
                    style: TextStyle(color: theme.colorScheme.error),
                  ),
                ),
                IconButton(
                  onPressed: _rooms.forgetAnswerNotice,
                  tooltip: managementText(context, 'Close'),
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
        if (_mayWrite)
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

  Widget _todoRows(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final todos = _rooms.todos;
    final tasks = [
      for (final todo in todos)
        (content: todo.title, status: todo.status.trayStatus),
    ];
    Widget action(
      String key,
      IconData icon,
      String tooltip,
      VoidCallback? onPressed,
    ) => IconButton(
      key: Key(key),
      tooltip: managementText(context, tooltip),
      iconSize: 14,
      padding: EdgeInsets.zero,
      constraints: const BoxConstraints.tightFor(width: 24, height: 24),
      style: IconButton.styleFrom(
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
        foregroundColor: colors.onSurfaceVariant,
      ),
      onPressed: onPressed,
      icon: Icon(icon),
    );
    return Padding(
      padding: const EdgeInsets.fromLTRB(8, 0, 8, 4),
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: colors.surfaceContainerHighest.withValues(alpha: 0.45),
          borderRadius: BorderRadius.circular(10),
          border: Border.all(color: colors.outlineVariant),
        ),
        child: ManagementTasksTray(
          keyPrefix: 'management-room-todos',
          title: 'Lead Todo {done}/{count}',
          tasks: tasks,
          open: true,
          onToggle: () {},
          showHeader: false,
          touch: widget.touch,
          itemDetails: (index, _) => todos[index].details,
          itemExpanded: (index, _) => _expandedTodoId == todos[index].id,
          onItemToggle: (index, _) {
            setState(() {
              final id = todos[index].id;
              _expandedTodoId = _expandedTodoId == id ? null : id;
            });
          },
          itemSubtitle: (index, _) {
            final todo = todos[index];
            final waitTitle = todo.waitTitle ?? todo.waitForAssignmentId;
            if (waitTitle == null || todo.status == .completed) return null;
            return managementText(
              context,
              todo.isWaiting ? 'Waiting for: {title}' : 'Ready: {title}',
              {'title': waitTitle},
            );
          },
          itemTrailing: _mayWrite
              ? (index, _) {
                  final todo = todos[index];
                  final done = todo.status == .completed;
                  return ManagementOfflineHold(
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        action(
                          'management-todo-up-${todo.id}',
                          Icons.arrow_upward,
                          'Move Up',
                          index > 0
                              ? () => unawaited(
                                  _rooms.moveTodo(todo.id, index - 1),
                                )
                              : null,
                        ),
                        action(
                          'management-todo-down-${todo.id}',
                          Icons.arrow_downward,
                          'Move Down',
                          index + 1 < todos.length
                              ? () => unawaited(
                                  _rooms.moveTodo(todo.id, index + 1),
                                )
                              : null,
                        ),
                        action(
                          'management-todo-toggle-${todo.id}',
                          done ? Icons.replay : Icons.check,
                          done ? 'Mark as Pending' : 'Mark as Done',
                          () => unawaited(_rooms.toggleTodoStatus(todo)),
                        ),
                        action(
                          'management-todo-delete-${todo.id}',
                          Icons.delete_outline,
                          'Delete Todo',
                          () => unawaited(_rooms.deleteTodo(todo.id)),
                        ),
                      ],
                    ),
                  );
                }
              : null,
        ),
      ),
    );
  }

  /// An old message may take many pages.
  Widget _progress(BuildContext context) => Padding(
    key: const Key('management-room-seeking'),
    padding: const EdgeInsets.only(left: 12),
    child: Row(
      children: [
        const SizedBox.square(
          dimension: 12,
          child: ManagementSpinner.indeterminate(size: 12, strokeWidth: 2),
        ),
        const SizedBox(width: 8),
        Expanded(
          child: ManagementText(
            'Looking for the message…',
            style: Theme.of(context).textTheme.bodySmall,
          ),
        ),
        TextButton(onPressed: _giveUp, child: const ManagementText('Cancel')),
      ],
    ),
  );

  /// Always in sight, whatever is shown.
  Widget? _approval() {
    if (!_mayWrite || !widget.canDecide) return null;
    final asked = _rooms.asked;
    if (asked == null) return null;
    final key = ValueKey('management-approval-${asked.key}');
    if (asked.lead case final lead?) {
      final approval = lead.approval!;
      return ManagementOfflineHold(
        reason: 'Connect to the host to answer this approval.',
        child: ManagementLeadApprovalCard(
          key: key,
          name: lead.name,
          approval: approval,
          count: asked.count,
          touch: widget.touch,
          onAnswer: (option) => unawaited(_rooms.decideLead(approval, option)),
        ),
      );
    }
    final item = asked.worker!;
    return ManagementOfflineHold(
      reason: 'Connect to the host to answer this approval.',
      child: ManagementRoomApprovalCard(
        key: key,
        item: item,
        approval: item.approval!,
        count: asked.count,
        touch: widget.touch,
        onAnswer: (allow) => unawaited(_rooms.decide(item, allow: allow)),
        onOpen: item.tabId == null || widget.openWorker == null
            ? null
            : () => unawaited(_openWorker(item)),
      ),
    );
  }

  /// Messages to Agents that show in full.
  final _opened = <String>{};

  Widget _entry(
    ManagementRoomMessage message,
    ManagementRoomMessageLook look, {
    bool inlineCardAnswer = false,
  }) {
    final actions = _actions(
      message,
      look.newest,
      look.report,
      look.belowReport,
    );
    final folds = managementRoomFolds(message);
    // Whoever looks for it wants to read it.
    if (folds && look.marked) _opened.add(message.id);
    return ManagementRoomMessageMenu(
      text: managementHostWords(context, message.text),
      touch: widget.touch,
      reply: actions.reply,
      showRelations: _rooms.showsRelations && !_rooms.isOutgoing(message)
          ? () => _showRelations(message.id)
          : null,
      takeBack: _mayWrite && _takesBack(message)
          ? () => unawaited(_rooms.takeBack(message))
          : null,
      pinned: _rooms.isPinned(message.id),
      pin: _mayWrite && _rooms.offers('pins') && !_rooms.isOutgoing(message)
          ? () => unawaited(
              _rooms.pin(message.id, pinned: !_rooms.isPinned(message.id)),
            )
          : null,
      builder: (tools) {
        ManagementRoomEntry entry({
          bool folded = false,
          VoidCallback? onFold,
        }) => ManagementRoomEntry(
          message: message,
          tools: tools,
          folded: folded,
          onFold: onFold,
          worker: _rooms.worker(message.assignmentId),
          sent: _sentTo(message),
          lastReport: look.report,
          accepted: look.accepted,
          takingBack: _rooms.isTakingBack(message.assignmentId ?? ''),
          accepting:
              look.report && _rooms.isAccepting(message.assignmentId ?? ''),
          notAccepted: look.report
              ? _rooms.notAccepted(message.assignmentId ?? '')
              : null,
          answers: _rooms.message(message.replyTo),
          loaded: _rooms.messages,
          choices: switch (message.question) {
            final asked? => widget.memory.roomChoices(
              message.id,
              asked.items.length,
            ),
            _ => null,
          },
          ownAnswers: _rooms.offers('ownAnswers'),
          answerWaits: _rooms.answerWaits(message.id),
          onCancelAnswer: () => _rooms.cancelAnswer(message.id),
          projectName: _rooms.showsAll
              ? _rooms.ofProject(message.projectId)?.name
              : null,
          actions: actions,
          told: look.open ? _rooms.worker(message.target?.id) : null,
          addedTo: _rooms.isFurtherRemoteMessage(message)
              ? _rooms.worker(message.target?.id)
              : null,
          marked: look.marked,
          touch: widget.touch,
          localFiles: widget.localFiles ?? !widget.touch,
          review: _review(message, look.newest),
          onOpenHandedOver: widget.onOpenChat,
          current: look.newest,
          changes: switch (message.changes) {
            final changes? when _rooms.offers('changes') =>
              ManagementRoomChangesCard(
                messageId: message.id,
                changes: changes,
                diffs: _diffs,
                touch: widget.touch,
                load: (file) => _rooms.changeOf(message.id, file),
              ),
            _ => null,
          },
          compactCardAnswer: inlineCardAnswer,
          cardAnswer: switch (message.question?.cardAnswerId) {
            final id? => _cardAnswer(id),
            null => null,
          },
        );
        if (inlineCardAnswer) return entry();
        return ManagementRoomFold(
          id: message.id,
          opened: _opened,
          builder: (open, toggle) =>
              entry(folded: folds && !open, onFold: folds ? toggle : null),
        );
      },
    );
  }

  Widget? _cardAnswer(String id) {
    final answer = _rooms.message(id);
    if (answer == null) return null;
    return KeyedSubtree(
      key: ValueKey('management-room-card-answer-$id'),
      child: _entry(answer, (
        newest: false,
        report: false,
        open: false,
        marked: false,
        accepted: null,
        belowReport: false,
      ), inlineCardAnswer: true),
    );
  }

  Widget _panelButton(
    BuildContext context,
    _Panel panel,
    IconData icon,
    String label,
  ) {
    final open = _covered == panel;
    final size = widget.touch ? 40.0 : 28.0;
    return IconButton(
      key: ValueKey('management-room-panel-${panel.name}'),
      tooltip: panel == _Panel.search
          ? '${managementText(context, label)} (${widget.searchShortcutLabel ?? (defaultTargetPlatform == TargetPlatform.macOS ? '⌘F' : 'Ctrl+F')})'
          : managementText(context, label),
      isSelected: open,
      iconSize: 16,
      padding: EdgeInsets.zero,
      constraints: BoxConstraints.tightFor(width: size, height: size),
      style: IconButton.styleFrom(
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
        foregroundColor: open
            ? ManagementColors.working
            : Theme.of(context).colorScheme.onSurfaceVariant,
      ),
      onPressed: () => _show(open ? null : panel),
      icon: Icon(icon),
    );
  }

  Widget _header(BuildContext context) {
    final theme = Theme.of(context);
    final lead = _rooms.leadName;
    final worktrees = _rooms.worktrees;
    final chosen = _rooms.worktree;
    Widget button(IconData icon, String label) => Padding(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 4),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 14, color: theme.colorScheme.onSurfaceVariant),
          const SizedBox(width: 4),
          Flexible(
            child: Text(
              label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall,
            ),
          ),
        ],
      ),
    );
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 6),
      decoration: BoxDecoration(
        border: Border(
          bottom: BorderSide(color: theme.colorScheme.outlineVariant),
        ),
      ),
      child: LayoutBuilder(
        builder: (context, size) => Row(
          children: [
            Expanded(
              child: Row(
                children: [
                  if (widget.titled)
                    Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 6),
                      child: ManagementText(
                        'Group Chat',
                        style: theme.textTheme.titleSmall,
                      ),
                    ),
                  Flexible(
                    child: ManagementProjectFilter(
                      key: const Key('management-room-project'),
                      tooltip: managementText(context, 'Show one project only'),
                      projects: [
                        for (final room in [
                          ..._rooms.rooms,
                          ..._rooms.remoteRooms,
                        ])
                          (
                            id: room.projectId,
                            name: room.name,
                            unread: room.unread,
                          ),
                      ],
                      chosen: _rooms.project ?? '',
                      touch: widget.touch,
                      onChosen: _rooms.open,
                      child: button(
                        Icons.filter_list,
                        _rooms.ofProject(_rooms.project)?.name ??
                            managementText(context, 'All Projects'),
                      ),
                    ),
                  ),
                  if (worktrees.length > 1 || chosen != null)
                    Flexible(
                      // The value is wrapped, because a menu ignores a null choice.
                      child: PopupMenuButton<(String?,)>(
                        key: const Key('management-room-worktree'),
                        tooltip: managementText(context, 'Filter by worktree'),
                        onSelected: (choice) => _rooms.filter(choice.$1),
                        itemBuilder: (context) => [
                          PopupMenuItem(
                            value: (null,),
                            child: ManagementText('All Worktrees'),
                          ),
                          for (final worktree in worktrees.entries)
                            PopupMenuItem(
                              value: (worktree.key,),
                              child: Text(worktree.value),
                            ),
                        ],
                        child: button(
                          Icons.account_tree_outlined,
                          worktrees[chosen] ??
                              managementText(context, 'All Worktrees'),
                        ),
                      ),
                    ),
                ],
              ),
            ),
            if (_rooms.offers('search'))
              _panelButton(
                context,
                _Panel.search,
                Icons.search,
                'Search Messages',
              ),
            if (_rooms.offers('board'))
              _panelButton(
                context,
                _Panel.board,
                Icons.view_column_outlined,
                'Board',
              ),
            if (_rooms.offers('followAgents'))
              _panelButton(
                context,
                _Panel.agents,
                Icons.group_add_outlined,
                'Agents in the Chat',
              ),
            // It stays where it is while the Host is unreachable.
            if (_rooms.showsLive case final live? when _mayWrite)
              PopupMenuButton<VoidCallback>(
                key: const Key('management-room-replies'),
                enabled: widget.canControl,
                tooltip: managementText(context, 'How Replies Appear'),
                onSelected: (change) => change(),
                itemBuilder: (context) => [
                  for (final (value, title, detail) in [
                    (
                      false,
                      'Final Answers Only',
                      'Short: one message when an Agent is done.',
                    ),
                    (
                      true,
                      'Show Everything Live',
                      'Everything an Agent says appears while it works.',
                    ),
                  ])
                    CheckedPopupMenuItem(
                      checked: value == live,
                      value: () => unawaited(_rooms.setShowsLive(live: value)),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          ManagementText(title),
                          ManagementText(
                            detail,
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                        ],
                      ),
                    ),
                  if (_rooms.undoes case final undoes?) ...[
                    const PopupMenuDivider(),
                    CheckedPopupMenuItem(
                      key: const Key('management-room-undo'),
                      checked: undoes,
                      value: () =>
                          unawaited(_rooms.setUndoes(enabled: !undoes)),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          const ManagementText('Undo Sending'),
                          ManagementText(
                            'A message waits 3 seconds before it leaves.',
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ],
                ],
                child: Padding(
                  padding: const EdgeInsets.all(6),
                  child: Icon(
                    live ? Icons.stream : Icons.short_text,
                    size: 16,
                    color: live
                        ? ManagementColors.working
                        : theme.colorScheme.onSurfaceVariant,
                  ),
                ),
              ),
            ConstrainedBox(
              constraints: BoxConstraints(maxWidth: size.maxWidth * 0.45),
              child: Tooltip(
                message: managementText(
                  context,
                  'Gets messages that name nobody',
                ),
                child: InkWell(
                  key: const Key('management-room-lead'),
                  borderRadius: BorderRadius.circular(4),
                  onTap: widget.canControl && _rooms.canSaveLead && lead != null
                      ? () => unawaited(
                          showManagementLeadSettings(context, rooms: _rooms),
                        )
                      : null,
                  child: button(
                    Icons.star_outline,
                    managementText(context, 'Lead: {name}', {
                      'name': lead ?? managementText(context, 'Nobody'),
                    }),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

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
    if (_offered.isNotEmpty) {
      final step = switch (key) {
        LogicalKeyboardKey.arrowUp => -1,
        LogicalKeyboardKey.arrowDown => 1,
        _ => 0,
      };
      if (step != 0) {
        setState(() {
          // Over those that cannot be chosen, unless there are only such.
          for (var tries = 0; tries < _offered.length; tries++) {
            _selected = (_selected + step) % _offered.length;
            if (_offered[_selected].closed == null) break;
          }
        });
        return KeyEventResult.handled;
      }
      if (key == LogicalKeyboardKey.enter || key == LogicalKeyboardKey.tab) {
        _choose(_offered[_selected]);
        return KeyEventResult.handled;
      }
      if (key == LogicalKeyboardKey.escape) {
        setState(() {
          _dismissed = true;
          _offered = const [];
        });
        return KeyEventResult.handled;
      }
    }
    if (managementTakesNextMessage(key) && _takeSuggestion()) {
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.escape &&
        (_target != null ||
            _replyTo != null ||
            _about != null ||
            _remote != null)) {
      setState(() {
        _clearRecipient();
        _about = null;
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
        _startIn = id;
        _about = null;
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
    _remote = null;
    _choice = (model: null, effort: null);
    _offer();
  });

  /// The worktree of a new Agent already names its project.
  Widget? _projectChoice(BuildContext context) {
    if (_remote case final remote?) {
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
        onRemove: _about == null ? null : () => setState(() => _about = null),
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
          else if (_offered.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(bottom: 6),
              child: ManagementSuggestionList(
                items: [
                  for (final offer in _offered)
                    (
                      insert: offer.target.id,
                      title: offer.target.name,
                      detail: _detail(offer),
                    ),
                ],
                selected: _selected,
                touch: widget.touch,
                // A computer, its project and why not, in full.
                stacked: widget.touch && _rooms.peers.isNotEmpty,
                unavailable: {
                  for (final (index, offer) in _offered.indexed)
                    if (offer.closed != null) index,
                },
                onChosen: (item) => _choose(
                  _offered.firstWhere(
                    (offer) => offer.target.id == item.insert,
                  ),
                ),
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
                if (_replyTo case final message?)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(8, 2, 8, 0),
                    child: Row(
                      children: [
                        Expanded(
                          child: Text(
                            '↪ ${(managementCardChoiceWords(context, _rooms.messages, message.id, message.text) ?? managementOwnAnswerWords(context, message.text)).trim().split('\n').first}',
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: theme.textTheme.bodySmall,
                          ),
                        ),
                        if (widget.touch) _removeButton(context),
                      ],
                    ),
                  ),
                if (_files.items.isNotEmpty && _takesFiles)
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
                if (_remoteProblem case final problem?)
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
