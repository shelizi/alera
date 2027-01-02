import 'dart:async';
import 'dart:math' as math;

import 'package:alera_management/alera_management.dart';
import 'package:flutter/foundation.dart';
import 'package:uuid/uuid.dart';

import 'management_host_reason.dart';
import 'management_remote_hosts.dart';
import 'management_room_agents_controller.dart';
import 'management_room_answers.dart';
import 'management_room_approvals.dart';
import 'management_room_changes_card.dart';
import 'management_room_history.dart';
import 'management_room_lead_setup.dart';
import 'management_room_outbox.dart';
import 'management_room_pinning.dart';
import 'management_room_read_marks.dart';
import 'management_room_todos.dart';
import 'management_room_work_actions.dart';
import 'management_suggestions.dart';

export 'management_room_lead_setup.dart';
export 'management_room_work_actions.dart';
export 'management_room_approvals.dart';

typedef _KeptRoom = ({
  List<ManagementRoomMessage> messages,
  ManagementRoomPage page,
  bool hasMore,
});

/// A lead's message stays the lead's on the other computer, so a confirmation
/// would not help.
const _leadWroteIt =
    'The lead wrote this message, and someone on the other computer is in charge now. Write it again yourself.';

/// Follows the group chat. The Host announces every change, so nothing is
/// polled.
class ManagementRoomsController extends ChangeNotifier {
  /// [changes] names the project a changed message is about, or null when any
  /// may have changed. [agents] is needed where [client] cannot list them.
  ManagementRoomsController(
    this._client,
    Stream<String?> changes, {
    Future<List<String>> Function()? agents,
    Stream<Object?>? agentChanges,
  }) : _agents = agents,
       openAgents = ManagementRoomAgents(_client, agentChanges) {
    _changes = changes.listen((project) {
      _supported = true;
      _revision++;
      unawaited(_loadRooms());
      if (_project != null &&
          (project == null || showsAll || project == _project)) {
        unawaited(_loadMessages());
      }
    }, onError: (Object _) {});
    unawaited(_loadRooms());
  }

  /// Grows whenever the Host may have something new, for what is loaded
  /// elsewhere.
  int get revision => _revision;
  int _revision = 0;

  /// A phone gets a new one with every connection.
  ManagementAgentClient get client => _client;
  ManagementAgentClient _client;
  set client(ManagementAgentClient value) {
    if (identical(value, _client)) return;
    _client = value;
    openAgents.client = value;
    _copies.forget();
    _remote.forget();
  }

  /// Whom the people and the page shown were read from. The Host of another
  /// client may not know them.
  ManagementAgentClient? _peopleFrom, _pageFrom;

  /// Whether everyone who can be written to was read through [client].
  bool get peopleCurrent =>
      _loaded &&
      identical(_peopleFrom, _client) &&
      identical(_pageFrom, _client);

  /// Those that are open somewhere, in the chat or not.
  final ManagementRoomAgents openAgents;
  final Future<List<String>> Function()? _agents;
  late final _remote = ManagementRemoteHosts(() => _client, _notify);
  late final StreamSubscription<String?> _changes;
  List<ManagementRoom> _rooms = const [];
  ManagementRoomState? _state;
  List<ManagementBot> _bots = const [];
  String? _project;
  String? _worktree;
  late final _history = ManagementRoomHistory(
    read: _read,
    maxPages: () => _maxPages,
    learn: (workers) => _workers = {
      for (final worker in workers) worker.id: worker,
      ..._workers,
    },
    changed: _notify,
  );
  List<ManagementRoomMessage> get _messages => _history.messages;
  set _messages(List<ManagementRoomMessage> value) => _history.messages = value;
  int get _epoch => _history.view;
  Map<String, ManagementAssignment> _workers = const {};
  Set<String> _reachable = const {};
  Map<(String, String), String> _chats = const {};

  /// What was last read of the messages shown.
  ManagementRoomPage? _page;

  /// Words of Bots whose message was not read yet. They stay until then, so
  /// they never vanish for a moment.
  List<ManagementRoomLiveReply> _finished = const [];

  /// Words that never become a message, as of a stopped answer, go away after
  /// this many more looks.
  static const _maxLooks = 8;
  int _looks = 0;
  Timer? _finishedAgain;

  /// Seconds between looks while answers take too long.
  static const _tryAgainAfter = managementRoomTryAgainAfter;
  Timer? _tryAgain;

  /// Answers in a row that took too long. They are counted apart, because the
  /// rooms may be answered while the messages never are.
  int _slowRooms = 0;
  int _slowMessages = 0;

  /// This many in a row are told, so nobody takes old messages for new ones.
  static const _slowTold = 3;

  /// Only what changed is read again.
  final _copies = ManagementRoomCopies();

  /// What was shown of other projects and worktrees.
  final _kept = <(String, String?), _KeptRoom>{};
  bool _loaded = false;
  bool _supported = true;
  bool _disposed = false;
  bool _knowsRead = false;

  bool _readingRooms = false;
  bool _roomsAgain = false;
  Future<void>? _roomsReading;
  bool _readingMessages = false;
  Future<void>? _reading;
  bool _messagesAgain = false;
  String? _error;
  ({String message, String error})? _notSentNow;
  static const _notLoaded = 'The group chat could not be loaded. Try again.';
  final _sent = <String>[];

  /// Told when a message written here may never reach its recipient: taken
  /// back, or not sent.
  void Function()? onLost;
  final _lost = <String>{};
  final _posted = <String>{};

  late final ManagementRoomOutbox _outbox = ManagementRoomOutbox(
    client: () => client,
    answers: () => _answers,
    agents: openAgents,
    ready: () => _state != null,
    starting: (outgoing) {
      if (outgoing.joined.isNotEmpty) {
        _joined[outgoing.id] = outgoing.joined;
        // Written here, so its failure is told here too.
        if (outgoing.joined.any(_posted.contains)) _posted.add(outgoing.id);
      }
      _lost.remove(outgoing.id);
      _error = null;
      _notify();
    },
    leftOut: (outgoing) => _leftOut(
      files: outgoing.attachments.isNotEmpty,
      several: outgoing.alsoTo.isNotEmpty,
      adds: outgoing.join != null,
    ),
    uploadChat: (outgoing) {
      final target = outgoing.target;
      return (target != null && target.bot
              ? chatOf(outgoing.projectId, target.id)
              : null) ??
          lead?.chatId;
    },
    worker: worker,
    confirmed: _confirmed,
    undoes: () => undoes ?? false,
    delivered: _delivered,
    reload: () {
      if (!_disposed && _project != null) unawaited(_loadMessages());
    },
    disposed: () => _disposed,
    notify: _notify,
  );
  List<ManagementRoomOutgoing> get _outgoing => _outbox.items;
  bool get _offline => _outbox.offline;
  bool get _forbidden => _outbox.forbidden;

  /// False for a Host without a group chat.
  bool get supported => _supported;

  /// What there is about each project.
  List<ManagementRoom> get rooms => _rooms;

  /// The only project shown, empty for all of them, or null while the group
  /// chat is closed.
  String? get project => _project;
  bool get showsAll => _project == '';
  int get unread =>
      _state?.unread ?? _rooms.fold(0, (sum, room) => sum + room.unread);

  /// Null without one. An archived lead gets no messages but can be set up
  /// again with what it had.
  ManagementRoomLead? get lead => _state?.lead;

  /// False for an older Host, which only names its lead.
  bool get canSaveLead => _state?.canSaveLead ?? false;

  /// Whether the Host can do it, such as `attachments`.
  bool offers(String feature) => _state?.features.contains(feature) ?? false;

  /// Whether the Host of [client] has said what it can. Until then [offers] is
  /// no reason to hold anything back: all of it is sent, and the Host answers.
  bool get featuresKnown => _state != null && identical(_peopleFrom, _client);

  /// The remembered fuzzy-search choice on a Host that supports it.
  bool get fuzzySearch =>
      offers('fuzzySearch') && (_state?.fuzzySearch ?? false);

  /// What the Agent of a Bot takes after a `/`.
  Future<List<ManagementCommand>> commands(String bot) async =>
      managementCommands(await client.roomCommands(bot));

  /// Who gets the messages that name nobody, or null when nobody does.
  String? get leadName {
    if (_state case final state? when state.canSaveLead) {
      return state.lead?.archived == false ? state.lead!.name : null;
    }
    final id = _state == null
        ? ofProject(_project)?.leadBotId
        : _state!.leadBotId;
    return _bots
        .where((bot) => bot.id == id && !bot.archived)
        .firstOrNull
        ?.name;
  }

  /// The lead as someone to write to.
  ManagementRoomTarget? get leadTarget {
    final id = _state == null
        ? ofProject(_project)?.leadBotId
        : lead?.id ?? _state!.leadBotId;
    final name = leadName;
    return id == null || name == null ? null : (bot: true, id: id, name: name);
  }

  late final _leadSetup = ManagementRoomLeadSetup(
    client: () => client,
    state: () => _state,
    offers: offers,
    act: _act,
    reload: _loadRooms,
    notify: _notify,
    error: () => _error,
    say: (problem) => _error = problem,
    agents: _agents,
  );

  /// What the lead can be.
  Future<List<String>> leadAgents() => _leadSetup.availableAgents();

  /// The Agent that is taking over the lead right now.
  String? get leadGoesTo => _leadSetup.goesTo;

  Future<void> offerLead(ManagementLeadDefaults defaults) =>
      _leadSetup.offer(defaults);

  /// What came of the last check by hand. Null before it, and again once
  /// something else is wrong.
  ManagementLeadLook? get leadCheck =>
      error == ManagementRoomLeadSetup.noAgent ? _leadSetup.look : null;

  /// Whether nobody leads because no Agent can be used.
  bool get lacksAgent => error == ManagementRoomLeadSetup.noAgent;

  Future<void> checkLeadAgain(ManagementLeadDefaults defaults) =>
      _leadSetup.checkAgain(defaults);

  Future<void> switchLead(String provider, ManagementLeadDefaults defaults) =>
      _leadSetup.switchTo(provider, defaults);

  /// Null when it could not be changed.
  Future<ManagementRoomLeadOptions?> setLeadOption(
    String option,
    String value,
  ) => _leadSetup.setOption(option, value);

  /// A choice or button about the lead's new conversation or its rules is on
  /// its way.
  bool get freshChatBusy => _freshChatBusy;
  bool _freshChatBusy = false;

  /// Whether the card in the chat shows all of it. Null until the user chose.
  bool? get freshCardOpen => _freshCardOpen;
  bool? _freshCardOpen;
  set freshCardOpen(bool? open) {
    _freshCardOpen = open;
    _notify();
  }

  /// The Host takes these as options of the lead.
  Future<bool> setFreshChat(String what, String value) async {
    if (_freshChatBusy) return false;
    _freshChatBusy = true;
    _notify();
    try {
      return await _act(
        () async {
          await client.setRoomLeadOption('freshChat.$what', value);
          await _loadRooms();
        },
        what == 'retireRule'
            ? 'The rule could not be removed. Try again.'
            : 'The conversation of the lead could not be renewed. Try again.',
        reasons: true,
      );
    } finally {
      _freshChatBusy = false;
      _notify();
    }
  }

  /// The Host takes these as options of the lead too.
  Future<bool> setAgentRenewal(String what, String value) => _act(
    () async {
      await client.setRoomLeadOption('agentRenewal.$what', value);
      await _loadRooms();
    },
    'The lead could not be changed. Wait until it has answered, then try again.',
    reasons: true,
  );

  /// The caller explains a failure, because it still holds what was entered.
  Future<bool> saveLead({
    required String instructions,
    required bool asksFirst,
    int? workerLimit,
    String? reportFormat,
    bool? quotaAutoResume,
    String? quotaHandover,
    int? quotaHandoverAfterMinutes,
    Map<String, int>? diskSpaceThresholds,
    List<ManagementDispatchOrderEntry>? dispatchOrder,
    String? dispatchOrderMode,
    bool? restrictDispatch,
    List<ManagementDispatchOrderEntry>? leadOrder,
  }) => _leadSetup.save(
    instructions: instructions,
    asksFirst: asksFirst,
    workerLimit: workerLimit,
    reportFormat: reportFormat,
    quotaAutoResume: quotaAutoResume,
    quotaHandover: quotaHandover,
    quotaHandoverAfterMinutes: quotaHandoverAfterMinutes,
    diskSpaceThresholds: diskSpaceThresholds,
    dispatchOrder: dispatchOrder,
    dispatchOrderMode: dispatchOrderMode,
    restrictDispatch: restrictDispatch,
    leadOrder: leadOrder,
  );

  ManagementRoom? ofProject(String? id) =>
      _rooms.where((room) => room.projectId == id).firstOrNull ??
      (managementIsRemoteProject(id)
          ? remoteRooms.where((room) => room.projectId == id).firstOrNull ??
                _remote.room(id)
          : null);

  /// The projects of other computers this chat has work of.
  List<ManagementRoom> get remoteRooms => [
    for (final room in _state?.remoteRooms ?? const <ManagementRemoteRoom>[])
      managementRemoteRoom(room.projectId, room.hostName, room.name),
  ];

  /// False in an app that must not offer anything on other computers.
  bool otherComputers = true;

  /// The other computers the Host may send work to. It names none to a phone
  /// that may not, and an older Host never does.
  List<ManagementRoomPeer> get peers =>
      otherComputers ? _state?.peers ?? const [] : const [];

  /// What they offer, once somebody looked for it.
  List<ManagementRemoteHost> get remoteHosts =>
      peers.isEmpty ? const [] : _remote.hosts;
  ManagementRemoteHost? remoteHost(String runtimeId) =>
      peers.isEmpty ? null : _remote.of(runtimeId);

  /// Whether both this Host and that computer take a model and a thinking
  /// level for work there.
  bool choosesModelOn(String runtimeId) =>
      offers('remoteModelChoice') &&
      (remoteHost(runtimeId)?.supportsModelChoice ?? false);

  /// Asks the other computers, if there are any.
  void lookForRemoteProjects() {
    if (peers.isNotEmpty) unawaited(_remote.look(refresh: true));
  }

  String? get worktree => _worktree;

  /// Oldest first.
  List<ManagementRoomMessage> get messages =>
      _outgoing.isEmpty && _undone.isEmpty
      ? _messages
      : [
          for (final message in _messages)
            if (!_undone.contains(message.id)) message,
          for (final outgoing in _outgoing)
            if (outgoing.message case final message
                when _shows(message) && !_byId.containsKey(message.id))
              message,
        ];

  /// The stored messages by ID. A long chat is looked through several times
  /// for every entry on screen.
  Map<String, ManagementRoomMessage> get _byId {
    if (!identical(_indexed, _messages)) {
      _indexed = _messages;
      _index = {for (final message in _messages) message.id: message};
    }
    return _index;
  }

  List<ManagementRoomMessage>? _indexed;
  Map<String, ManagementRoomMessage> _index = const {};

  /// Whether the filter lets it through.
  bool _shows(ManagementRoomMessage message) =>
      (showsAll || message.projectId == _project) &&
      (_worktree == null || message.workspaceId == _worktree);

  /// Shares what is on its way with whoever keeps it while this is closed.
  /// [kept] is told when it has to be written down again, and [ready] ends once
  /// what an earlier start left is there.
  void keepOutgoing(
    List<ManagementRoomOutgoing> outgoing, {
    Map<String, ManagementWaitingAnswer>? answers,
    Future<bool> Function()? kept,
    Future<void>? ready,
  }) {
    _outbox.keepIn(outgoing, waitingAnswers: answers, kept: kept, ready: ready);
  }

  bool get offline => _offline;

  /// Whether the answer to a question waits for the Host or is on its way.
  bool answerWaits(String question) => _answers.waiting.containsKey(question);

  /// Takes back an answer that has not left, so it can be changed.
  void cancelAnswer(String question) => _answers.cancel(question);

  /// Why an answer that waited was not sent after all.
  String? get answerNotice => _answers.notice;

  void forgetAnswerNotice() {
    _answers.notice = null;
    _notify();
  }

  /// Whether the Host cannot be asked, and whether the user may not write. In
  /// both cases messages wait here; once neither holds they leave.
  void hold({required bool offline, required bool forbidden}) {
    if (offline == _offline && forbidden == _forbidden) return;
    final reread = _offline && !offline && _error == _notLoaded;
    // It is read again, and said again if that fails.
    if (reread) _error = null;
    final back = _outbox.block(offline: offline, forbidden: forbidden);
    _notify();
    if (reread) refresh();
    if (back) _outbox.sendWaiting();
  }

  /// Sends what waits where no group chat is shown, and tells why an answer
  /// was not sent after all.
  Future<String?> flushAnswers() async {
    await _loadRooms();
    _outbox.sendWaiting();
    await _outbox.line;
    return _answers.notice;
  }

  /// Whether it has not reached the Host.
  bool isOutgoing(ManagementRoomMessage message) =>
      message.sequence == ManagementRoomOutgoing.sequence;

  /// Whether the Host tells of everything shown here, so catching up can wait.
  /// Signing in to an Agent or installing one happens outside of it.
  bool get changesAnnounced =>
      _roomsKnown &&
      _error != _notLoaded &&
      _state?.changesAnnounced == true &&
      _state?.leadMissing == null &&
      _state?.lead?.signedOut != true;

  /// Catches up with whatever was not announced, such as while the Host was
  /// away.
  void refresh() {
    _revision++;
    unawaited(_loadRooms());
    if (_project != null) unawaited(_loadMessages());
  }

  /// Asks again by itself after an answer took too long. The connection is
  /// still there then, so what is shown stays and nothing is reported.
  void _tryAgainLater() {
    if (_disposed || _tryAgain?.isActive == true) return;
    final tries = math.max(_slowRooms, _slowMessages) - 1;
    final wait = _tryAgainAfter[tries.clamp(0, _tryAgainAfter.length - 1)];
    _tryAgain = Timer(Duration(seconds: wait), refresh);
  }

  /// Whether the Host has not answered for a while. It is still asked.
  bool get stillTrying => _slowRooms >= _slowTold || _slowMessages >= _slowTold;

  bool get hasMore => _history.hasMore;

  /// What the user wrote, also when the filter hides it.
  List<String> get sentTexts {
    final loaded = [
      for (final message in messages)
        if (message.author == ManagementRoomAuthor.user) message.text,
    ];
    return [
      for (final text in _sent)
        if (!loaded.contains(text)) text,
      ...loaded,
    ];
  }

  bool get loaded => _loaded;

  /// Another app, or this one at its start, may have set up a lead since.
  /// A Host out of reach is said elsewhere, so that alone is no failure here.
  String? get error =>
      _error == ManagementRoomLeadSetup.noAgent && lead != null ||
          _error == _notLoaded && _offline
      ? null
      : _error;

  /// What keeps the programs that lead first from being used.
  List<ManagementJson> get leadProblems =>
      error != ManagementRoomLeadSetup.noAgent
      ? const []
      : [
          for (final problem in _state?.leadMissing?.problems ?? const [])
            // Claude Code is the usual lead. Another matters when it is there.
            if (problem['provider'] == 'claude' ||
                problem['problem'] != 'missing')
              problem,
        ];
  ManagementAssignment? worker(String? id) => _workers[id];
  bool isReachable(String? id) => _reachable.contains(id);
  List<ManagementBot> get bots => _bots;
  ManagementRoomMessage? message(String? id) =>
      _byId[id] ??
      _outgoing.where((outgoing) => outgoing.id == id).firstOrNull?.message;
  String? chatOf(String project, String bot) =>
      _chats[(project, bot)] ??
      _chats.entries.where((chat) => chat.key.$2 == bot).firstOrNull?.value;

  /// Worktrees of the workers in the project shown, for the filter.
  Map<String, String> get worktrees => {
    for (final worker in _workers.values)
      if (worker.projectId == _project && worker.workspaceId.isNotEmpty)
        worker.workspaceId: worker.workspaceName,
  };

  /// Everyone who can be written to, whatever the filter shows.
  List<ManagementRoomTarget> get targets => [
    for (final bot in _bots)
      if (!bot.archived) (bot: true, id: bot.id, name: bot.name),
    for (final worker in _workers.values)
      if (_reachable.contains(worker.id))
        (bot: false, id: worker.id, name: worker.profileName),
  ];

  /// Every worker that was seen since the group chat was opened.
  Iterable<ManagementAssignment> get knownWorkers => _workers.values;

  /// The pinned messages of the projects shown, the newest pin first.
  List<ManagementRoomMessage> get pins => !offers('pins')
      ? const []
      : [
          for (final pin in _state!.pins)
            if (_shows(pin)) pin,
        ];
  bool isPinned(String message) =>
      _state?.pins.any((pin) => pin.id == message) ?? false;

  late final _pinning = ManagementRoomPinning(
    client: () => client,
    act: _act,
    reload: _loadRooms,
  );
  Future<bool> pin(String message, {required bool pinned}) =>
      _pinning.pin(message, pinned: pinned);

  /// Those the Host still tells about, whether or not they can be written to.
  List<ManagementAssignment> get workers {
    final told = {
      ..._reachable,
      for (final worker in _state?.people.workers ?? const [])
        worker.id as String,
    };
    return [
      for (final worker in _workers.values)
        if (told.contains(worker.id)) worker,
    ];
  }

  /// Agents that can start, and the worktrees for them. Those of the project
  /// shown come first.
  List<ManagementRoomStartAgent> get agents =>
      startWorktrees.isEmpty ? const [] : _state!.people.agents;
  List<ManagementRoomStartWorktree> get startWorktrees {
    final all = _state?.people.worktrees ?? const [];
    return [
      ...all.where((worktree) => worktree.projectId == _project),
      ...all.where((worktree) => worktree.projectId != _project),
    ];
  }

  void open(String? project) {
    if (project == _project) return;
    _keep();
    _project = project;
    _worktree = null;
    _restart();
  }

  void filter(String? worktree) {
    if (worktree == _worktree) return;
    _keep();
    _worktree = worktree;
    _restart();
  }

  /// Coming back starts with what was there, not with nothing.
  void _keep() {
    final (project, page) = (_project, _page);
    if (project == null || page == null) return;
    final key = (project, _worktree);
    _kept.remove(key);
    _kept[key] = (messages: _messages, page: page, hasMore: _history.hasMore);
    if (_kept.length > 4) _kept.remove(_kept.keys.first);
  }

  void _restart() {
    final kept = _kept.remove((_project ?? '', _worktree));
    _history.restart(kept?.messages, more: kept?.hasMore);
    _workers = {
      for (final worker in _state?.people.workers ?? const [])
        worker.id: worker,
    };
    for (final worker in kept?.page.workers ?? const <ManagementAssignment>[]) {
      _workers.putIfAbsent(worker.id, () => worker);
    }
    _reachable = _state?.people.reachable ?? const {};
    _chats = kept?.page.chats ?? const {};
    _page = null;
    _finished = const [];
    _finishedAgain?.cancel();
    _loaded = false;
    _error = null;
    _notify();
    if (_project != null) unawaited(_loadMessages());
  }

  Future<void> _loadRooms() async {
    if (_disposed) return;
    if (_readingRooms) {
      _roomsAgain = true;
      return;
    }
    await (_roomsReading = _readRooms());
    // Such as after one of them has answered.
    if (!_disposed && peers.isNotEmpty) _remote.follow();
  }

  /// Whether the last look at the rooms was answered.
  bool _roomsKnown = false;

  Future<void> _readRooms() async {
    _readingRooms = true;
    try {
      do {
        _roomsAgain = false;
        final asked = _client;
        final ((rooms, state), bots) = await (
          client.rooms(_copies),
          client.bots(),
        ).wait;
        _roomsKnown = true;
        _roomsAnswered();
        final first = !identical(_peopleFrom, asked);
        _peopleFrom = asked;
        if (state != null &&
            managementSameJson(state.source, _state?.source) &&
            managementSameJson(
              [for (final bot in bots.bots) bot.toJson()],
              [for (final bot in _bots) bot.toJson()],
            )) {
          // The same as before is news from a new client.
          if (first) _notify();
          continue;
        }
        if (_project != null) {
          final finished = [
            for (final reply in _state?.live ?? const [])
              if (reply.text.trim().isNotEmpty &&
                  state?.live.any(
                        (now) =>
                            now.botId == reply.botId &&
                            now.text.startsWith(reply.text),
                      ) !=
                      true)
                reply,
          ];
          if (finished.isNotEmpty) {
            _finished = [..._finished, ...finished];
            _looks = 0;
            unawaited(_loadMessages());
          }
        }
        _rooms = rooms;
        _state = state;
        if (state != null) {
          _workers = {
            ..._workers,
            for (final worker in state.people.workers) worker.id: worker,
          };
          _reachable = {...state.people.reachable, ...?_page?.reachable};
        }
        _bots = bots.bots;
        if (_project case final shown?
            when shown.isNotEmpty && ofProject(shown) == null) {
          open('');
        }
        _notify();
        // Those of an earlier start waited for the group chat to be known.
        _outbox.sendWaiting();
      } while (_roomsAgain && !_disposed);
    } on ParallelWaitError catch (error) {
      _roomsKnown = false;
      if ('${error.errors}'.contains('Unknown management')) _supported = false;
      if (error.errors case (AsyncError? rooms, AsyncError? bots)
          when [rooms, bots].nonNulls.every(_tookTooLong)) {
        _slowRooms++;
        _tryAgainLater();
      } else {
        _slowRooms = 0;
      }
      _notify();
    } finally {
      _readingRooms = false;
      if (!_knowsRead) {
        _knowsRead = true;
        _notify();
      }
    }
  }

  /// What was read may be the same as before, which tells nobody.
  void _roomsAnswered() {
    final told = stillTrying;
    _slowRooms = 0;
    if (told != stillTrying) _notify();
  }

  void _messagesAnswered() {
    final told = stillTrying;
    _slowMessages = 0;
    if (told != stillTrying) _notify();
  }

  static bool _tookTooLong(AsyncError error) => error.error is TimeoutException;

  Future<ManagementRoomPage> _read([int? before]) => client.roomMessages(
    projectId: showsAll ? null : _project,
    workspaceId: _worktree,
    before: before,
    copies: before == null ? _copies : null,
  );

  /// Whoever asks meanwhile waits for the same reading, which looks again.
  Future<void> _loadMessages() async {
    if (_readingMessages) {
      _messagesAgain = true;
      return _reading;
    }
    await (_reading = _readMessages());
  }

  Future<void> _readMessages() async {
    _readingMessages = true;
    try {
      // Before that is known the page comes without a version, so all of it
      // would come again with the next change, such as the message just sent.
      if (_client.isRemote && !_copies.knowsHost) {
        await _roomsReading?.catchError((Object _) {});
      }
      do {
        _messagesAgain = false;
        final epoch = _epoch;
        final finished = _finished;
        final asked = _client;
        try {
          final page = await _read();
          final between = await _history.missed(page, asked: epoch);
          _messagesAnswered();
          if (_disposed || epoch != _epoch) {
            _messagesAgain = _project != null;
            continue;
          }
          if (finished.isEmpty &&
              _error != _notLoaded &&
              managementSameJson(page.source, _page?.source)) {
            if (!identical(_pageFrom, asked)) {
              _pageFrom = asked;
              _notify();
            }
            continue;
          }
          _page = page;
          _history.take(page, between);
          final arrived = _outbox.arrived(page.messages);
          _workers = {
            ..._workers,
            for (final worker in page.workers) worker.id: worker,
          };
          // The page only knows the workers of the project shown.
          _reachable = {...?_state?.people.reachable, ...page.reachable};
          _chats = page.chats;
          if (_error == _notLoaded) _error = null;
          _forgetSentNow();
          _loaded = true;
          _pageFrom = asked;
          if (arrived) _outbox.keepWaiting();
        } on TimeoutException {
          _slowMessages++;
          _tryAgainLater();
        } catch (_) {
          _slowMessages = 0;
          if (epoch == _epoch) {
            _error = _notLoaded;
          }
        }
        _finished = [
          for (final reply in _finished)
            if (!_said(reply) &&
                (_looks < _maxLooks || !finished.contains(reply)))
              reply,
        ];
        _finishedAgain?.cancel();
        if (_finished.isNotEmpty) {
          _looks++;
          // The Host tells when it is stored, but that may be missed.
          _finishedAgain = Timer(
            const Duration(seconds: 1),
            () => unawaited(_loadMessages()),
          );
        }
        _notify();
      } while (_messagesAgain && !_disposed);
    } finally {
      _readingMessages = false;
    }
  }

  /// Pages read back at most, such as to join what was there before a long
  /// absence. Those of a remote app have half as many messages.
  int get _maxPages => _client.isRemote ? 20 : 10;

  /// Null for an older Host, which only shows answers.
  bool? get showsLive => _state?.showsLive;

  /// One for each Bot: what it said before, then what it says now.
  List<ManagementRoomLiveReply> get live {
    final shown = <String, ManagementRoomLiveReply>{};
    for (final reply in [..._finished, ...?_state?.live]) {
      if (_said(reply)) continue;
      final before = shown[reply.botId];
      shown[reply.botId] = before == null
          ? reply
          : (
              botId: reply.botId,
              name: reply.name,
              text: reply.text.trim().isEmpty
                  ? before.text
                  : '${before.text}\n\n${reply.text}',
              tool: reply.tool,
            );
    }
    return [...shown.values];
  }

  /// Whether its message is there already.
  bool _said(ManagementRoomLiveReply reply) {
    final text = reply.text.trim();
    return text.isNotEmpty &&
        _messages.reversed
            .take(20)
            .any(
              (message) =>
                  message.authorId == reply.botId &&
                  message.text.trim().endsWith(text),
            );
  }

  Future<bool> setShowsLive({required bool live}) => _act(() async {
    await client.setRoomLiveReplies(live: live);
    await _loadRooms();
  }, 'The setting could not be changed. Try again.');

  /// The computer whose lead settings can be reviewed on this one.
  String? get settingsNews => _state?.settingsNews;

  /// Null for an older Host, and 0 for no limit.
  int? get workerLimit =>
      offers('workerLimit') ? (_state?.workerLimit ?? 0) : null;
  String? get reportFormat =>
      offers('reportFormat') ? (_state?.reportFormat ?? 'outline') : null;
  bool? get quotaAutoResume =>
      offers('quotaAutoResume') ? (_state?.quotaAutoResume ?? true) : null;
  String? get quotaHandover =>
      offers('quotaHandover') ? (_state?.quotaHandover ?? 'auto') : null;
  int? get quotaHandoverAfterMinutes => offers('quotaHandover')
      ? (_state?.quotaHandoverAfterMinutes ?? 60)
      : null;
  String? get dispatchOrderMode => offers('dispatchOrderMode')
      ? (_state?.dispatchOrderMode ?? 'auto')
      : null;
  List<ManagementDispatchOrderPreview> get dispatchOrderPreview =>
      _state?.dispatchOrderPreview ?? const [];
  Map<String, int>? get diskSpaceThresholds => offers('diskSpaceThresholds')
      ? (_state?.diskSpaceThresholds ?? const {})
      : null;

  /// Null for an older Host.
  List<ManagementDispatchOrderEntry>? get leadOrder =>
      offers('leadOrder') ? (_state?.leadOrder ?? const []) : null;

  bool? get restrictDispatch => _state?.restrictDispatch;

  List<ManagementDispatchOrderEntry>? get dispatchOrder =>
      offers('dispatchOrder') ? (_state?.dispatchOrder ?? const []) : null;

  int? get wakesADay => offers('wakesADay') ? _state?.wakesADay : null;
  int? get remindMinutes => offers('reminder') ? _state?.remindMinutes : null;
  ManagementReportDelay? get reportDelay =>
      offers('reportDelay') ? _state?.reportDelay : null;
  ManagementWakeDay? get wakesToday =>
      offers('reportDelay') ? _state?.wakesToday : null;

  /// Ends the wait of a finished report.
  Future<bool> handNow(ManagementAssignment item) => _act(() async {
    await client.handLeadReportNow(item.id);
    if (_project != null) await _loadMessages();
  }, 'The report could not be handed to the lead.');
  ManagementKeepWarm? get keepWarm =>
      offers('keepWarm') ? _state?.keepWarm : null;

  /// Changes one of these settings.
  Future<bool> setChecks(Future<void> Function() change) => _act(() async {
    await change();
    await _loadRooms();
  }, 'The setting could not be changed. Try again.');

  /// Null for an older Host.
  bool? get undoes => offers('undo') ? (_state?.undoSeconds ?? 0) > 0 : null;
  Future<bool> setUndoes({required bool enabled}) => _act(() async {
    await client.setRoomUndo(enabled: enabled);
    await _loadRooms();
  }, 'The setting could not be changed. Try again.');

  /// What the messages that wait a moment were made of.
  final _held = <String, ManagementRoomOutgoing>{};
  final _undone = <String>{};

  /// Keeps a waiting message from leaving and gives back what it was made of,
  /// if it was written here. False when it was too late.
  Future<(bool, ManagementRoomOutgoing?)> undo(
    ManagementRoomMessage message,
  ) async {
    final undone = await cancel(message);
    if (undone) {
      _undone.add(message.id);
      _notify();
    }
    return (undone, undone ? _held.remove(message.id) : null);
  }

  Future<bool> takeBack(ManagementRoomMessage message) => _act(() async {
    await client.recallRoomMessage(message.id);
    onLost?.call();
    if (_project != null) await _loadMessages();
  }, 'The message could not be taken back.');

  /// False for an older Host.
  bool get showsRelations => _state?.showsRelations ?? false;
  Future<List<ManagementRoomMessage>> relations(String id) async =>
      (await client.roomRelations(id)).messages;

  /// One message as the Host has it now, with the work it is about. Null when
  /// it is not stored any more.
  Future<ManagementRoomMessage?> look(String id) async {
    try {
      final page = await client.roomRelations(id);
      _workers = {
        ..._workers,
        for (final worker in page.workers) worker.id: worker,
      };
      return page.messages.where((message) => message.id == id).firstOrNull;
    } catch (error) {
      if (managementHostReason(error) == 'Message not found.') return null;
      rethrow;
    }
  }

  /// Reads back until [id] is there. False when it is too far away, or when
  /// the filter hides it.
  Future<bool> reach(String id) =>
      _history.readBackUntil(() => message(id) != null);

  /// The most messages between here and one that is looked for among all
  /// projects. Beyond that its own project, of which the Host keeps fewer, is
  /// read instead.
  static const _farAway = 2400;

  /// Shows [found] wherever it is: it leaves a filter that hides it and reads
  /// back until it is there. False when that failed, null when it was given up
  /// because [still] is false or something else was chosen to be shown.
  Future<bool?> find(
    ManagementRoomMessage found, {
    required bool Function() still,
  }) async {
    if (message(found.id) != null) return true;
    if (!showsAll && found.projectId != _project) {
      open('');
    } else if (_worktree != null && found.workspaceId != _worktree) {
      filter(null);
    }
    var epoch = _epoch;
    bool current() => still() && !_disposed && epoch == _epoch;
    await _untilLoaded(current);
    if (!current()) return null;
    // Kept from the last visit, or not told yet that there is a new one.
    if ((_messages.lastOrNull?.sequence ?? 0) < found.sequence) {
      await _loadMessages();
      if (!current()) return null;
    }
    final newest = _messages.firstOrNull?.sequence ?? 0;
    if (showsAll &&
        newest - found.sequence > _farAway &&
        ofProject(found.projectId) != null) {
      open(found.projectId);
      epoch = _epoch;
      await _untilLoaded(current);
    }
    while (current()) {
      if (message(found.id) != null) return true;
      final first = _messages.firstOrNull?.sequence;
      if (!hasMore || first == null || first <= found.sequence) return false;
      await loadOlder();
      if (current() && _messages.firstOrNull?.sequence == first) return false;
    }
    return null;
  }

  /// Until the messages were read once, or could not be.
  Future<void> _untilLoaded(bool Function() still) async {
    final done = Completer<void>();
    void look() {
      if (!done.isCompleted && (_loaded || _error == _notLoaded || !still())) {
        done.complete();
      }
    }

    addListener(look);
    look();
    await done.future;
    if (!_disposed) removeListener(look);
  }

  Future<void> loadOlder() => _history.loadOlder();

  /// Whether the Host has said which messages are new, or could not.
  bool get knowsRead => _knowsRead;

  /// Whether that is still missing.
  bool get missesRead => _state == null && _rooms.isEmpty;

  late final _marks = ManagementRoomReadMarks(
    client: () => client,
    readInAll: () => _state?.readSequence ?? 0,
    readIn: (project) => ofProject(project)?.readSequence ?? 0,
    unreadShown: () => showsAll ? unread : ofProject(_project)?.unread ?? 0,
  );

  /// The oldest loaded message that nobody has seen.
  String? get firstUnread => _marks.firstUnread(_messages);

  /// Reads back until a message is there that was seen before.
  Future<void> reachRead() => _marks.reachRead(_history);

  /// Remembers that everything up to the message [id] was seen, or up to the
  /// newest one.
  void markRead([String? id]) {
    final project = _project;
    final last = _byId[id] ?? _messages.lastOrNull;
    if (last == null || project == null || _worktree != null) return;
    _marks.markRead(project, last);
  }

  /// What a message is about. A new Agent and a worker bring their project
  /// along. Then the [chosen] one counts, then that of the answered message,
  /// and last the one shown.
  String projectOf({
    ManagementRoomTarget? target,
    ManagementRoomMessage? reply,
    String? startIn,
    String? chosen,
  }) {
    final project =
        startWorktrees
            .where((worktree) => worktree.id == startIn)
            .firstOrNull
            ?.projectId ??
        (target == null || target.bot
            ? null
            : _workers[target.id]?.projectId) ??
        chosen ??
        reply?.projectId ??
        _project ??
        '';
    // Nobody on this computer has that project.
    return managementIsRemoteProject(project) ? '' : project;
  }

  /// The last tasks sent to another computer, which it may still refuse.
  final _sentElsewhere = <String, ManagementRoomOutgoing>{};

  /// What the message [id] was made of, when it asked another computer for a
  /// new Agent and was written here.
  ManagementRoomOutgoing? remoteTask(String id) =>
      _outgoing
          .where((sent) => sent.id == id && sent.remote != null)
          .firstOrNull ??
      _sentElsewhere[id];

  /// What the other computers offer, for a task that is taken up again.
  Future<void> findRemoteProjects() async {
    if (peers.isNotEmpty) await _remote.look(refresh: true);
  }

  void report(String problem) {
    _error = problem;
    _notify();
  }

  /// The newest message written on this device.
  String? lastSent;

  /// The IDs that were joined into a message, by its ID.
  final _joined = <String, List<String>>{};

  /// The IDs under which the message [id] was written.
  List<String> writtenAs(String id) => [id, ...?_joined[id]];

  /// Shows the message at once and sends it. False when it cannot be sent at
  /// all, so the text stays where it was written. With [startIn], a new Agent
  /// of the profile [target] starts in that worktree and gets the text as its
  /// task. With [remote] it starts on another computer, and [target] only names
  /// it. The Agent [join] is added to the chat before it gets the text.
  bool post(
    String text, {
    required String project,
    ManagementRoomTarget? target,
    List<ManagementRoomTarget> alsoTo = const [],
    String? replyTo,
    ManagementRoomMessage? quoted,
    String? startIn,
    ManagementRemoteStart? remote,
    ManagementWorkerChoice choice = (model: null, effort: null),
    ManagementRoomAgent? join,
    List<ManagementAttachment> attachments = const [],
  }) {
    if (project.isEmpty && _state == null && _rooms.isNotEmpty) {
      _error = 'Choose a project first. The Host is older than this app.';
      _notify();
      return false;
    }
    if (remote != null &&
        attachments.isNotEmpty &&
        _remote.of(remote.runtimeId)?.supportsAttachments != true) {
      _error = 'The other computer does not support receiving files yet. Update Alera there.';
      _notify();
      return false;
    }
    // Otherwise what was just written would not show.
    if (_project != null &&
        (remote != null
            ? _project != project
            : managementIsRemoteProject(_project))) {
      open('');
    }
    if (_outbox.refuses(
      needsHost: startIn != null || remote != null || join != null,
    )) {
      return false;
    }
    final worker = target == null || target.bot ? null : _workers[target.id];
    // [quoted] stands for the answered message while it is not loaded.
    final answered = message(replyTo) ?? quoted;
    final outgoing = ManagementRoomOutgoing(
      id: const Uuid().v4(),
      text: text,
      projectId: project,
      workspaceId:
          startIn ??
          join?.workspaceId ??
          (worker == null && project == _project ? _worktree : null),
      target: target,
      alsoTo: alsoTo,
      replyTo: replyTo,
      quote:
          answered == null ||
              answered.authorName.isEmpty && answered.text.isEmpty
          ? null
          : (author: answered.authorName, text: answered.text),
      startIn: startIn,
      remote: remote,
      choice: choice,
      join: join,
      attachments: attachments,
      sentAt: DateTime.now(),
    );
    _posted.add(outgoing.id);
    lastSent = outgoing.id;
    _outbox.add(outgoing);
    return true;
  }

  /// Takes over what the Host stored. A future only where it has to be read.
  Future<void>? _delivered(
    ManagementRoomOutgoing outgoing,
    ManagementRoomMessage? stored,
  ) {
    final words = managementWordsOnly(outgoing.text);
    if (words.isNotEmpty) _sent.add(words);
    if (stored != null && stored.held) _held[stored.id] = outgoing;
    if (outgoing.remote != null) {
      _sentElsewhere[outgoing.id] = outgoing;
      if (_sentElsewhere.length > 20) {
        _sentElsewhere.remove(_sentElsewhere.keys.first);
      }
    }
    if (stored == null) {
      if (_project != null) return _loadMessages();
    } else if (_shows(stored) && _loaded) {
      _messages = [
        for (final message in _messages)
          if (message.id != stored.id) message,
        stored,
      ]..sort((a, b) => a.sequence.compareTo(b.sequence));
    }
    return null;
  }

  /// Takes a message that was never handed to the Host out of the queue, to
  /// be written again. Null once it may have left.
  ManagementRoomOutgoing? takeWaiting(String id) => _outbox.takeWaiting(id);

  /// Drops a message that could not be sent.
  void discard(ManagementRoomMessage message) => _outbox.discard(message.id);

  Future<bool> cancel(ManagementRoomMessage message) async {
    final cancelled = await _act(
      () => client.cancelRoomMessage(message.id),
      'The message is already on its way.',
      reasons: isFurtherRemoteMessage(message),
    );
    if (cancelled) onLost?.call();
    return cancelled;
  }

  Future<bool> sendNow(ManagementRoomMessage message) async {
    final sent = await _act(
      () => client.sendRoomMessageNow(message.id),
      'The worker could not be interrupted. Its state may have changed.',
      reasons: true,
    );
    final error = _error;
    _notSentNow = sent || error == null
        ? null
        : (message: message.id, error: error);
    _forgetSentNow();
    _notify();
    return sent;
  }

  /// Why a message still waits is of no interest once it left the queue.
  void _forgetSentNow() {
    final failed = _notSentNow;
    if (failed == null ||
        (_byId[failed.message]?.isAny({ManagementRoomDelivery.queued}) ??
            false)) {
      return;
    }
    _notSentNow = null;
    if (_error == failed.error) _error = null;
  }

  late final ManagementRoomAnswers _answers = ManagementRoomAnswers(
    client: () => client,
    act: _act,
    offline: () => _offline,
    forbidden: () => _forbidden,
    disposed: () => _disposed,
    noAnswer: (error) => _outbox.noAnswer(error),
    looks: () => showsRelations,
    look: look,
    keep: () => _outbox.keepWaiting(),
    sendLater: () => _outbox.sendLater(),
    lost: () => onLost?.call(),
    refresh: refresh,
    notify: _notify,
  );

  /// False while it has not reached the Host. See [ManagementRoomAnswers].
  Future<bool> answer(
    ManagementRoomMessage message,
    List<List<int>> choices, [
    List<String?> own = const [],
  ]) => _answers.answer(message, choices, own);

  /// Everything that waits for the user, whatever project is shown.
  List<ManagementRoomMessage> get questions => _state?.questions ?? const [];
  List<ManagementRoomWaitingBot> get waiting => _state?.waiting ?? const [];

  /// An Agent still shows its question in its Terminal, so only an answer
  /// lets it go on.
  bool canDismiss(ManagementRoomMessage message) =>
      offers('waiting') &&
      (message.question?.waits ?? false) &&
      (message.assignmentId == null ||
          worker(message.assignmentId)?.workerBotId != null);

  Future<bool> sendToAgent(ManagementRoomMessage message) =>
      _answers.sendToAgent(message);

  Future<bool> dismiss(ManagementRoomMessage message, String text) =>
      _answers.dismiss(message, text);

  Future<bool> resolveBotCreation(
    ManagementRoomMessage message,
    bool approved,
  ) => _answers.resolveBotCreation(message, approved);

  /// Set by the view. Without it nothing is confirmed.
  ManagementTakenOverQuestion? confirmTakenOver;

  /// Sends an order to [work] as the user gave it, and once more with the
  /// confirmation when the Host said that the work was taken over and the user
  /// agreed. False when the user did not.
  Future<bool> _confirmed(
    String work,
    ManagementPeerOrder order,
    Future<void> Function(bool confirmed) send,
  ) async {
    try {
      await send(false);
    } catch (error) {
      if (error is! ManagementCodedFailure || error.code != 'taken_over') {
        rethrow;
      }
      final ask = confirmTakenOver;
      if (ask == null ||
          !await ask(order, worker(work)?.remote?.hostName ?? '')) {
        return false;
      }
      await send(true);
    }
    return true;
  }

  /// A further message of work on another computer, not the one that asked for
  /// the work, which has the ID of the work.
  bool isFurtherRemoteMessage(ManagementRoomMessage message) {
    final target = message.target;
    return managementIsRemoteProject(message.projectId) &&
        target != null &&
        !target.bot &&
        target.id != message.id;
  }

  late final _work = ManagementRoomWorkActions(
    client: () => client,
    act: _act,
    confirmed: _confirmed,
    notify: _notify,
    refresh: refresh,
    reload: () => !_disposed && _project != null ? _loadMessages() : null,
  );

  bool isTakingBack(String worker) => _work.isTakingBack(worker);
  Future<bool> takeBackRemote(ManagementAssignment item) =>
      _work.takeBackRemote(item);

  Future<bool> takeOverPeer(ManagementAssignment item) => _work.peerOrder(
    () => client.takeOverPeerWork(item.id),
    'The work could not be taken over. Try again.',
  );
  Future<bool> handBackPeer(ManagementAssignment item) => _work.peerOrder(
    () => client.handBackPeerWork(item.id),
    'The work could not be handed back. Try again.',
  );
  Future<bool> askLeadForPeer(ManagementAssignment item) => _work.peerOrder(
    () => client.askLeadForPeerWork(item.id),
    'The lead could not be asked. Try again.',
  );

  /// Why a message that was written before cannot be sent through this Host as
  /// it is. Nothing of it is left out.
  String? _leftOut({
    required bool files,
    required bool several,
    required bool adds,
  }) {
    if (!featuresKnown) return null;
    if (files && !offers('attachments')) {
      return 'This Host does not take files now. Write the message again without them.';
    }
    if (several && !offers('severalBots')) {
      return 'This Host sends to one Bot at a time. Write to each Bot on its own.';
    }
    if (adds && !offers('followAgents')) {
      return 'This Host cannot add Agents now. Write to someone else.';
    }
    return null;
  }

  Future<bool> retry(ManagementRoomMessage message) async {
    if (_outbox.retry(message.id)) return true;
    final problem = _leftOut(
      files: message.attachments.any((file) => !file.deleted),
      several: message.targets.length > 1,
      adds: false,
    );
    if (problem != null) {
      report(problem);
      return false;
    }
    final further = isFurtherRemoteMessage(message);
    final work = further ? message.target!.id : message.id;
    var leadWroteIt = false;
    final sent = await _act(
      () async {
        if (message.author == ManagementRoomAuthor.user) {
          await _confirmed(
            work,
            ManagementPeerOrder.retry,
            (confirmed) =>
                client.retryRoomMessage(message.id, confirmed: confirmed),
          );
          return;
        }
        try {
          await client.retryRoomMessage(message.id);
        } on ManagementCodedFailure catch (error) {
          leadWroteIt = error.code == 'taken_over';
          rethrow;
        }
      },
      'The message could not be sent. The recipient may be gone.',
      reasons: further || worker(message.id)?.remote != null,
    );
    if (leadWroteIt) {
      _error = _leadWroteIt;
      _notify();
    }
    return sent;
  }

  bool isAccepting(String worker) => _work.isAccepting(worker);

  /// Why it could not be marked as done. It belongs to the card, because the
  /// line above the composer may be far from it.
  String? notAccepted(String worker) =>
      _work.refusal(worker) ?? this.worker(worker)?.leadCheckProblem;

  /// Whether the user can end this report, or ask the lead to check it. A
  /// phone cannot end work at an older Host.
  bool canFinish(ManagementAssignment item, {required bool decides}) =>
      switch (item.remote) {
        final remote? => remote.canAccept,
        null =>
          item.waitsForUser &&
              (item.leadCheck != null || decides || offers('accept')),
      };

  /// What the button of a report does.
  Future<bool> finish(ManagementAssignment item) => _work.finish(item);

  /// Finished work that its Bot, or the user, still checks. The oldest first.
  List<ManagementAssignment> get reported => [
    for (final worker in workers)
      // The computer it ran on is where it is checked.
      if (worker.remote == null &&
          worker.state == ManagementAssignmentState.reported &&
          (_worktree == null || worker.workspaceId == _worktree))
        worker,
  ]..sort((a, b) => _reportedAt(a).compareTo(_reportedAt(b)));

  static DateTime _reportedAt(ManagementAssignment item) =>
      item.reportedAt ?? item.updatedAt ?? DateTime(0);

  /// The card with its last report. An older Host does not name it.
  String? reportOf(ManagementAssignment item) =>
      item.reportMessageId ??
      _messages.reversed
          .where(
            (message) =>
                message.assignmentId == item.id &&
                message.event == ManagementAssignmentState.reported,
          )
          .firstOrNull
          ?.id;

  /// The card an acceptance is about.
  String? acceptedReport(ManagementRoomMessage message) =>
      message.event != ManagementAssignmentState.accepted
      ? null
      : switch (worker(message.assignmentId)) {
          final item? when item.state == ManagementAssignmentState.accepted =>
            reportOf(item),
          _ => null,
        };
  Future<bool> stop(ManagementAssignment item) => _work.stop(item);

  Future<bool> checkRemote(ManagementAssignment item) => _act(
    () => client.checkRemoteWork(item.id),
    'The other computer could not be asked. Try again.',
    reasons: true,
  );

  late final _approvals = ManagementRoomApprovals(
    client: () => client,
    act: _act,
    notify: _notify,
    refresh: refresh,
  );

  /// The one request to show, and how many there are.
  ManagementRoomAsked? get asked =>
      _approvals.asked(lead, offers('approvals') ? workers : const []);

  /// Gives the lead one of the [ManagementLeadApproval.permission] options.
  /// Null cancels its request.
  Future<bool> decideLead(ManagementLeadApproval asked, String? option) =>
      _approvals.decideLead(asked, option);

  Future<bool> decide(ManagementAssignment item, {required bool allow}) =>
      _approvals.decide(item, allow: allow);

  /// Whether an Agent is being closed or opened right now.
  bool isChanging(String worker) => _work.isChanging(worker);

  /// The last closed Agent, when it left something uncommitted behind.
  ({String name, ManagementRoomClosing closing})? get leftBehind =>
      _work.leftBehind;
  void forgetLeftBehind() => _work.forgetLeftBehind();

  /// Null when it failed. Not closed means that the user has to confirm.
  Future<ManagementRoomClosing?> close(
    ManagementAssignment item, {
    bool confirmed = false,
  }) => _work.close(item, confirmed: confirmed);

  Future<bool> reopen(ManagementAssignment item) => _work.reopen(item);

  /// What the work behind a report did to [file], drawn like the change of a
  /// tool call.
  Future<ManagementToolDetail> changeOf(
    String message,
    ManagementFileChange file,
  ) async {
    final diff = await client.roomChangeDiff(message, file.path);
    return managementChangeDetail(file, diff.patch, diff.truncated);
  }

  /// Ordered todos owned by the lead Bot, separate from `live.plan`.
  List<ManagementLeadTodo> get todos =>
      _todoActions.shown(_state?.todos ?? const []);

  late final _todoActions = ManagementRoomTodos(
    client: () => client,
    act: _act,
    refresh: refresh,
    changed: _notify,
  );
  Future<bool> moveTodo(String id, int order) => _todoActions.move(id, order);
  Future<bool> keepTodoOpen(ManagementLeadTodo todo, bool enabled) =>
      _todoActions.keepOpen(todo, enabled);

  Future<bool> toggleTodoStatus(ManagementLeadTodo todo) =>
      _todoActions.toggle(todo);
  bool deletingTodo(String id) => _todoActions.deleting(id);
  void deleteTodo(String id) => _todoActions.delete(id);
  void undoDeleteTodo(String id) => _todoActions.undo(id);
  void sendDeletedTodos() => _todoActions.sendWaiting();

  /// Ends what the Agent of a Bot is doing for the group chat.
  Future<bool> stopAnswer(String bot) async {
    var stopped = true;
    final asked = await _act(
      () async => stopped = await client.stopRoomAnswer(bot),
      'The answer could not be stopped. Try again.',
    );
    if (!stopped) {
      _error = 'Nothing was stopped, because it works on something else.';
      _notify();
    }
    if (asked) refresh();
    return asked && stopped;
  }

  /// With [reasons] a refusal of the Host is shown in its own words.
  Future<bool> _act(
    FutureOr<void> Function() action,
    String failure, {
    bool reasons = false,
  }) async {
    _error = null;
    try {
      await action();
      return true;
    } catch (error) {
      _error = (reasons ? managementHostReason(error) : null) ?? failure;
      return false;
    } finally {
      _notify();
    }
  }

  void _notify() {
    _tellLost();
    if (!_disposed) notifyListeners();
  }

  void _tellLost() {
    final failed = [
      for (final outgoing in _outgoing)
        if (outgoing.problem != null) outgoing.id,
      if (_posted.isNotEmpty)
        for (final message in _messages)
          if (_posted.contains(message.id) &&
              message.delivery == ManagementRoomDelivery.failed)
            message.id,
    ];
    for (final id in failed) {
      if (_lost.add(id)) onLost?.call();
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _todoActions.close();
    _history.close();
    _leadSetup.close();
    _finishedAgain?.cancel();
    _tryAgain?.cancel();
    _outbox.dispose();
    unawaited(_changes.cancel());
    openAgents.dispose();
    super.dispose();
  }
}
