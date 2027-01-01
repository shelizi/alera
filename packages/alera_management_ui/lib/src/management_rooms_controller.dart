import 'management_close_question.dart';

import 'dart:async';
import 'dart:math' as math;

import 'package:alera_management/alera_management.dart';
import 'package:flutter/foundation.dart';
import 'package:uuid/uuid.dart';

import 'management_host_reason.dart';
import 'management_available_agents.dart';
import 'management_remote_hosts.dart';
import 'management_room_agents_controller.dart';
import 'management_room_changes_card.dart';
import 'management_suggestions.dart';

/// What the user orders from work on another computer.
enum ManagementPeerOrder { send, retry, accept, stop }

/// Asks the user whether an order goes out although someone on [computer] is in
/// charge of the work.
typedef ManagementTakenOverQuestion = Future<bool> Function(
  ManagementPeerOrder order,
  String computer,
);

/// What a lead starts with, in the language of the user.
typedef ManagementLeadDefaults = ({String name, String instructions});

/// A request of the [lead] or of a [worker], one of [count].
typedef ManagementRoomAsked = ({
  String key,
  ManagementRoomLead? lead,
  ManagementAssignment? worker,
  int count,
});

typedef _KeptRoom = ({
  List<ManagementRoomMessage> messages,
  ManagementRoomPage page,
  bool hasMore,
});

/// A look for an Agent that the user asked for.
enum ManagementLeadLook { checking, nothing }

/// A lead's message stays the lead's on the other computer, so a confirmation
/// would not help.
const _leadWroteIt =
    'The lead wrote this message, and someone on the other computer is in charge now. Write it again yourself.';

class _NotConfirmed implements Exception {
  const _NotConfirmed();
}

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
  int _epoch = 0;
  List<ManagementRoomMessage> _messages = const [];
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
  static const _tryAgainAfter = [2, 5, 10, 20];
  Timer? _tryAgain;

  /// Sends again what got no answer while the link still looks there.
  Timer? _sendAgain;
  int _unanswered = 0;

  /// Whether [error] leaves open what the Host would say.
  bool _noAnswer(Object error) =>
      error is ManagementUnanswered ||
      error is TimeoutException ||
      _offline && managementHostReason(error) == null;

  /// With the link lost, what waits leaves when it is back. It may also be the
  /// error that comes first, or a link that never shows as lost.
  void _sendLater() {
    if (_disposed || _sendAgain?.isActive == true) return;
    final wait =
        _tryAgainAfter[math.min(_unanswered++, _tryAgainAfter.length - 1)];
    _sendAgain = Timer(Duration(seconds: wait), _sendWaiting);
  }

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
  bool _hasMore = false;
  Future<void>? _older;
  bool _loaded = false;
  bool _supported = true;
  bool _disposed = false;
  bool _knowsRead = false;

  /// What was shown up to here, by project, until the Host confirms it.
  final _seen = <String, int>{};
  bool _readingRooms = false;
  bool _roomsAgain = false;
  Future<void>? _roomsReading;
  bool _readingMessages = false;
  Future<void>? _reading;
  bool _messagesAgain = false;
  String? _error;
  ({String message, String error})? _notSentNow;
  static const _notLoaded = 'The group chat could not be loaded. Try again.';
  String? _leadGoesTo;
  final _sent = <String>[];
  bool _leadOffered = false;
  Timer? _leadAgain;
  ManagementLeadLook? _leadCheck;

  /// Told when a message written here may never reach its recipient: taken
  /// back, or not sent.
  void Function()? onLost;
  final _lost = <String>{};
  final _posted = <String>{};

  /// In the order in which they were sent.
  List<ManagementRoomOutgoing> _outgoing = [];
  Future<void> _line = Future.value();

  /// Further messages of work on another computer wait only for each other:
  /// one of them may wait for the user to answer.
  final _workLines = <String, Future<void>>{};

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

  /// What the lead can be. Its Agent stays a choice even when it is not ready,
  /// so the rest can still be changed.
  Future<List<String>> leadAgents() async {
    var agents = const <String>[];
    try {
      agents = await (_agents?.call() ?? managementAvailableAgents(client));
    } catch (_) {
      // Shown as none, which says what to check.
    }
    final current = lead?.provider;
    return [
      ...agents,
      if (current != null && !agents.contains(current)) current,
    ];
  }

  /// The Agent that is taking over the lead right now.
  String? get leadGoesTo => _leadGoesTo;

  /// The group chat has a lead from the start. A failure is not repeated with
  /// every change, only a while later.
  Future<void> offerLead(ManagementLeadDefaults defaults) async {
    if (_leadOffered || !canSaveLead || lead != null) return;
    _leadOffered = true;
    if (offers('ensureLead')) return _ensureLead(defaults);
    final agents = await leadAgents();
    // Another app may have been faster.
    if (_disposed || lead != null) return;
    final provider = const [
      'claude',
      'codex',
    ].where(agents.contains).followedBy(agents).firstOrNull;
    if (provider != null) return switchLead(provider, defaults);
    _error = _noAgent;
    _notify();
  }

  /// The Host chooses the Agent, so two apps never make two leads.
  Future<void> _ensureLead(
    ManagementLeadDefaults defaults, {
    bool recheck = false,
  }) async {
    ManagementRoomLead? made;
    try {
      made = await client.ensureRoomLead(
        name: defaults.name,
        instructions: defaults.instructions,
        recheck: recheck && offers('recheckLead'),
      );
    } catch (_) {
      // Tried again below, like without an Agent.
    }
    if (_disposed) return;
    if (made != null || lead != null) {
      if (_error == _noAgent) _error = null;
      return _loadRooms();
    }
    // The Host may still look for one, or say why it found none.
    await _loadRooms();
    if (_disposed) return;
    if (_state?.leadMissing?.looking != true) _error = _noAgent;
    _leadAgain?.cancel();
    _leadAgain = Timer(const Duration(seconds: 30), () {
      _leadOffered = false;
      _notify();
    });
    _notify();
  }

  /// What came of the last check by hand. Null before it, and again once
  /// something else is wrong.
  ManagementLeadLook? get leadCheck => error == _noAgent ? _leadCheck : null;

  /// Whether nobody leads because no Agent can be used.
  bool get lacksAgent => error == _noAgent;

  /// The user installed or repaired an Agent and does not want to wait for the
  /// next look.
  Future<void> checkLeadAgain(ManagementLeadDefaults defaults) async {
    if (_leadCheck == .checking || lead != null) return;
    _leadCheck = .checking;
    _leadAgain?.cancel();
    _notify();
    if (offers('ensureLead')) {
      // The shell of the user may still be asked where programs are.
      for (var look = 0; look < 10; look++) {
        if (look > 0) await Future<void>.delayed(const Duration(seconds: 2));
        if (_disposed) return;
        await _ensureLead(defaults, recheck: look == 0);
        if (_disposed) return;
        if (lead != null || _state?.leadMissing?.looking != true) break;
      }
    } else {
      _leadOffered = false;
      await offerLead(defaults);
      if (_disposed) return;
    }
    _leadCheck = .nothing;
    _notify();
  }

  static const _noAgent =
      'No Agent is ready to use. Install and sign in to one first.';

  /// Leaves everything but the Agent as it is. Without a lead it creates one,
  /// and an archived lead comes back.
  Future<void> switchLead(
    String provider,
    ManagementLeadDefaults defaults,
  ) async {
    final lead = this.lead;
    if (_leadGoesTo != null ||
        lead?.archived == false && provider == lead?.provider) {
      return;
    }
    _leadGoesTo = provider;
    await _act(
      () async {
        await client.saveRoomLead(
          name: lead?.name ?? defaults.name,
          instructions: lead?.instructions ?? defaults.instructions,
          provider: provider,
          asksFirst: lead?.asksFirst ?? false,
        );
        await _loadRooms();
      },
      lead == null
          ? 'The lead could not be set up. Choose an Agent at the bottom right.'
          : 'The lead could not be changed. Wait until it has answered, then try again.',
    );
    _leadGoesTo = null;
    _notify();
  }

  /// Null when it could not be changed.
  Future<ManagementRoomLeadOptions?> setLeadOption(
    String option,
    String value,
  ) async {
    ManagementRoomLeadOptions? answer;
    await _act(
      () async => answer = await client.setRoomLeadOption(option, value),
      'The model could not be changed. Wait until the lead has answered, then try again.',
    );
    if (answer != null) unawaited(_loadRooms());
    return answer;
  }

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
            ? 'The rule could not be disabled. Try again.'
            : 'The conversation of the lead could not be renewed. Try again.',
        reasons: true,
      );
    } finally {
      _freshChatBusy = false;
      _notify();
    }
  }

  /// The caller explains a failure, because it still holds what was entered.
  /// [workerLimit] is null when it stays as it is, and 0 for no limit.
  /// [dispatchOrder] is null when it stays as it is.
  Future<bool> saveLead({
    required String instructions,
    required bool asksFirst,
    int? workerLimit,
    String? reportFormat,
    List<ManagementDispatchOrderEntry>? dispatchOrder,
    List<ManagementDispatchOrderEntry>? leadOrder,
  }) async {
    final lead = this.lead;
    final provider = lead?.provider;
    if (lead == null || provider == null) return false;
    // The lead cannot change while it answers, but the limit, format, and order can.
    final same =
        lead.instructions == instructions && lead.asksFirst == asksFirst;
    try {
      if ((workerLimit == null &&
              reportFormat == null &&
              dispatchOrder == null &&
              leadOrder == null) ||
          !same) {
        await client.saveRoomLead(
          name: lead.name,
          instructions: instructions,
          provider: provider,
          asksFirst: asksFirst,
        );
      }
      if (workerLimit != null) {
        await client.setBotWorkerLimit(workerLimit == 0 ? null : workerLimit);
      }
      if (reportFormat != null) {
        await client.setBotReportFormat(reportFormat);
      }
      if (leadOrder != null) await client.setLeadOrder(leadOrder);
      if (dispatchOrder != null) {
        await client.setBotDispatchOrder(dispatchOrder);
      }
    } catch (_) {
      return false;
    }
    unawaited(_loadRooms());
    return true;
  }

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
    _writeDown = kept;
    if (answers != null && !identical(answers, _answers)) {
      answers.addAll(_answers);
      _answers = answers;
    }
    if (!identical(outgoing, _outgoing)) {
      outgoing.addAll(_outgoing);
      _outgoing = outgoing;
    }
    if (ready == null) return;
    unawaited(
      ready.then((_) {
        if (_disposed) return;
        for (final each in _outgoing) {
          each
            ..offline = _offline
            ..forbidden = _forbidden;
        }
        _notify();
        _sendWaiting();
      }),
    );
  }

  Future<bool> Function()? _writeDown;
  bool _toldFiles = false;
  bool _offline = false;
  bool _forbidden = false;
  bool get offline => _offline;

  Map<String, ManagementWaitingAnswer> _answers = {};

  /// Whether the answer to a question waits for the Host or is on its way.
  bool answerWaits(String question) => _answers.containsKey(question);

  /// Takes back an answer that has not left, so it can be changed.
  void cancelAnswer(String question) {
    if (_answers.remove(question) == null) return;
    _keepWaiting();
    _notify();
  }

  /// Why an answer that waited was not sent after all.
  String? get answerNotice => _answerNotice;
  String? _answerNotice;

  void forgetAnswerNotice() {
    _answerNotice = null;
    _notify();
  }

  /// Those in [_line] or on their way now.
  final _sending = <String>{};

  void _keepWaiting() => unawaited(
    _writeDown?.call().then((leftOut) {
      if (leftOut && !_toldFiles && !_disposed) {
        _answerNotice = 'No room to keep the files of waiting messages. A reload loses them.';
        _notify();
      }
      _toldFiles = leftOut;
    }),
  );

  /// Whether the Host cannot be asked, and whether the user may not write. In
  /// both cases messages wait here; once neither holds they leave.
  void hold({required bool offline, required bool forbidden}) {
    if (offline == _offline && forbidden == _forbidden) return;
    final back = (_offline || _forbidden) && !offline && !forbidden;
    final reread = _offline && !offline && _error == _notLoaded;
    // It is read again, and said again if that fails.
    if (reread) _error = null;
    _offline = offline;
    _forbidden = forbidden;
    for (final each in _outgoing) {
      each
        ..offline = offline
        ..forbidden = forbidden;
    }
    _notify();
    if (reread) refresh();
    if (back) _sendWaiting();
  }

  /// What waits goes out in the order in which it was written: first what the
  /// Host may already have, with the same ID, then the rest, joined where the
  /// readers are the same.
  void _sendWaiting() {
    if (_disposed || _offline || _forbidden) return;
    for (final answer in [..._answers.values]) {
      if (_sending.add(answer.id)) {
        _line = _line.then(
          (_) =>
              _sendAnswer(answer)
                  .whenComplete(() => _sending.remove(answer.id)),
        );
      }
    }
    if (_state == null) return;
    final next = <ManagementRoomOutgoing>[];
    var together = <ManagementRoomOutgoing>[];
    void join() {
      next.addAll(managementMergeWaiting(together, () => const Uuid().v4()));
      together = [];
    }

    final send = <ManagementRoomOutgoing>[];
    for (final each in _outgoing) {
      if (each.waiting && !_sending.contains(each.id)) {
        together.add(each);
        continue;
      }
      join();
      next.add(each);
    }
    join();
    for (final each in next) {
      if ((each.waiting || each.unconfirmed) && !_sending.contains(each.id)) {
        send.add(each);
      }
    }
    if (send.isEmpty) return;
    _outgoing
      ..clear()
      ..addAll(next);
    for (final each in send) {
      // Its ID is fixed from here on, whatever happens to the app.
      each
        ..waiting = false
        ..unconfirmed = true;
    }
    _keepWaiting();
    send.forEach(_send);
  }

  /// Sends what waits where no group chat is shown, and tells why an answer
  /// was not sent after all.
  Future<String?> flushAnswers() async {
    await _loadRooms();
    _sendWaiting();
    await _line;
    return _answerNotice;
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

  bool get hasMore => _hasMore;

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
      _error == _noAgent && lead != null || _error == _notLoaded && _offline
      ? null
      : _error;

  /// What keeps the programs that lead first from being used.
  List<ManagementJson> get leadProblems => error != _noAgent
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

  Future<bool> pin(String message, {required bool pinned}) => _act(
    () async {
      await client.pinRoomMessage(message, pinned: pinned);
      await _loadRooms();
    },
    pinned
        ? 'The message could not be pinned. Try again.'
        : 'The message could not be unpinned. Try again.',
  );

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
    _kept[key] = (messages: _messages, page: page, hasMore: _hasMore);
    if (_kept.length > 4) _kept.remove(_kept.keys.first);
  }

  void _restart() {
    _epoch++;
    final kept = _kept.remove((_project ?? '', _worktree));
    _messages = kept?.messages ?? const [];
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
    _hasMore = kept?.hasMore ?? false;
    _loaded = false;
    _older = null;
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
        _sendWaiting();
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
          final between = await _missed(page, epoch);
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
          final first = page.messages.firstOrNull?.sequence;
          // After a very long absence there are still messages in between.
          final gap = between == null;
          final older = [
            if (first != null && !gap)
              for (final message in _messages)
                if (message.sequence < first) message,
          ];
          // Written after this page was read.
          final last = page.messages.lastOrNull?.sequence ?? 0;
          final newer = _messages.where((message) => message.sequence > last);
          _messages = [...older, ...?between, ...page.messages, ...newer];
          final waited = _outgoing.length;
          _outgoing.removeWhere(
            (outgoing) =>
                page.messages.any((message) => message.id == outgoing.id),
          );
          final arrived = _outgoing.length < waited;
          if (older.isEmpty) _hasMore = page.hasMore;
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
          if (arrived) _keepWaiting();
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

  /// What was written between the messages that are shown and [page], so that
  /// nobody who reads loses them. Null when that is too much.
  Future<List<ManagementRoomMessage>?> _missed(
    ManagementRoomPage page,
    int epoch,
  ) async {
    final known = _messages.lastOrNull?.sequence;
    var between = <ManagementRoomMessage>[];
    var (first, more) = (page.messages.firstOrNull?.sequence, page.hasMore);
    for (var pages = 0; ; pages++) {
      if (first == null || !more || known != null && known >= first) {
        return between;
      }
      if (known == null || pages == _maxPages) return null;
      final before = await _read(first);
      if (_disposed || epoch != _epoch) return null;
      between = [
        for (final message in before.messages)
          if (message.sequence > known) message,
        ...between,
      ];
      _workers = {
        for (final worker in before.workers) worker.id: worker,
        ..._workers,
      };
      final reached = before.messages.firstOrNull?.sequence;
      if (reached == null || reached >= first) return between;
      (first, more) = (reached, before.hasMore);
    }
  }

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

  /// Null for an older Host.
  List<ManagementDispatchOrderEntry>? get leadOrder =>
      offers('leadOrder') ? (_state?.leadOrder ?? const []) : null;

  List<ManagementDispatchOrderEntry>? get dispatchOrder =>
      offers('dispatchOrder') ? (_state?.dispatchOrder ?? const []) : null;

  int? get wakesADay => offers('wakesADay') ? _state?.wakesADay : null;
  int? get remindMinutes => offers('reminder') ? _state?.remindMinutes : null;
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
  Future<bool> reach(String id) async {
    for (var page = 0; page < _maxPages; page++) {
      if (message(id) != null) return true;
      final first = _messages.firstOrNull?.sequence;
      if (!_hasMore || _disposed) return false;
      await loadOlder();
      if (_messages.firstOrNull?.sequence == first) return false;
    }
    return message(id) != null;
  }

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
      if (!_hasMore || first == null || first <= found.sequence) return false;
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

  Future<void> loadOlder() async {
    final first = _messages.firstOrNull;
    if (!_hasMore || first == null) return;
    // Whoever asks meanwhile waits for the same messages.
    if (_older case final reading?) return reading;
    final reading = _older = _readOlder(first.sequence);
    await reading;
    if (identical(_older, reading)) _older = null;
  }

  Future<void> _readOlder(int before) async {
    final epoch = _epoch;
    try {
      final page = await _read(before);
      if (_disposed || epoch != _epoch) return;
      _messages = [...page.messages, ..._messages];
      _hasMore = page.hasMore;
      // What is newer was read later, so it wins.
      _workers = {
        for (final worker in page.workers) worker.id: worker,
        ..._workers,
      };
    } catch (_) {
      // Asked again with the next scroll.
    }
    _notify();
  }

  /// Whether the Host has said which messages are new, or could not.
  bool get knowsRead => _knowsRead;

  /// Whether that is still missing.
  bool get missesRead => _state == null && _rooms.isEmpty;

  int get _unreadShown => showsAll ? unread : ofProject(_project)?.unread ?? 0;

  /// What was read in one project alone is not new in the whole either.
  int _readOf(String project) => [
    _state?.readSequence ?? 0,
    ofProject(project)?.readSequence ?? 0,
    _seen[''] ?? 0,
    _seen[project] ?? 0,
  ].reduce(math.max);

  bool _isUnread(ManagementRoomMessage message) =>
      message.author != ManagementRoomAuthor.user &&
      message.sequence > _readOf(message.projectId);

  /// The oldest loaded message that nobody has seen.
  String? get firstUnread =>
      _unreadShown == 0 ? null : _messages.where(_isUnread).firstOrNull?.id;

  /// Reads back until a message is there that was seen before.
  Future<void> reachRead() async {
    if (_unreadShown == 0) return;
    for (var page = 0; page < _maxPages; page++) {
      final first = _messages.firstOrNull;
      if (!_hasMore || _disposed || first == null) return;
      if (first.sequence <= _readOf(first.projectId)) return;
      await loadOlder();
      if (_messages.firstOrNull?.sequence == first.sequence) return;
    }
  }

  /// Remembers that everything up to the message [id] was seen, or up to the
  /// newest one.
  void markRead([String? id]) {
    final project = _project;
    final last = _byId[id] ?? _messages.lastOrNull;
    if (last == null || project == null || _worktree != null) return;
    final read = showsAll
        ? _state?.readSequence ?? 0
        : ofProject(project)?.readSequence ?? 0;
    final seen = last.sequence;
    if (_unreadShown == 0 || seen <= math.max(read, _seen[project] ?? 0)) {
      return;
    }
    _seen[project] = seen;
    unawaited(
      client
          .markRoomRead(project, seen)
          .then<void>(
            (_) {},
            // Asked again with the next look.
            onError: (Object _) {
              if (_seen[project] == seen) _seen.remove(project);
            },
          ),
    );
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
    // An Agent is only started or added while the Host is there to do it.
    if ((_offline || _forbidden) &&
        (_forbidden || startIn != null || remote != null || join != null)) {
      return false;
    }
    final worker = target == null || target.bot ? null : _workers[target.id];
    final answered = message(replyTo);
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
      quote: answered == null
          ? null
          : (author: answered.authorName, text: answered.text),
      startIn: startIn,
      remote: remote,
      choice: choice,
      join: join,
      attachments: attachments,
      sentAt: DateTime.now(),
    );
    _outgoing.add(outgoing);
    _posted.add(outgoing.id);
    lastSent = outgoing.id;
    if (_offline) {
      outgoing
        ..waiting = true
        ..offline = true;
      _keepWaiting();
      _notify();
    } else {
      _send(outgoing);
    }
    return true;
  }

  /// One after the other, so the Host stores them in this order. A start takes
  /// long and holds up nothing.
  void _send(ManagementRoomOutgoing outgoing) {
    _sending.add(outgoing.id);
    _lost.remove(outgoing.id);
    outgoing.problem = null;
    _error = null;
    _notify();
    final target = outgoing.target;
    final elsewhere =
        target != null && !target.bot && worker(target.id)?.remote != null
        ? target.id
        : null;
    Future<void> deliver() =>
        _deliver(outgoing)
            .whenComplete(() => _sending.remove(outgoing.id))
            .whenComplete(_keepWaiting);
    if (outgoing.startIn != null || outgoing.remote != null) {
      unawaited(deliver());
    } else if (elsewhere != null) {
      _workLines[elsewhere] = (_workLines[elsewhere] ?? Future.value()).then(
        (_) => deliver(),
      );
    } else {
      _line = _line.then((_) => deliver());
    }
  }

  /// An upload belongs to a chat: that of the Bot asked, or of the lead.
  Future<void> _upload(ManagementRoomOutgoing outgoing) async {
    if (outgoing.attachments.every((file) => file.ready)) return;
    final target = outgoing.target;
    final chat =
        (target != null && target.bot
            ? chatOf(outgoing.projectId, target.id)
            : null) ??
        lead?.chatId;
    if (chat == null) throw StateError('No chat holds uploads');
    for (final (index, file) in outgoing.attachments.indexed) {
      if (file.ready) continue;
      final saved = await client.upload(chat, const Uuid().v4(), file);
      outgoing.attachments = [...outgoing.attachments]..[index] = saved;
    }
  }

  Future<void> _deliver(ManagementRoomOutgoing outgoing) async {
    // The link went while it waited for its turn.
    if ((_offline || _forbidden) && outgoing.isPlain) {
      outgoing.waiting = !outgoing.unconfirmed;
      return _notify();
    }
    // Taken back before its turn came.
    if (!_outgoing.contains(outgoing)) return;
    final startIn = outgoing.startIn;
    // Also one that waited while the Host was changed.
    final leftOut = _leftOut(
      files: outgoing.attachments.isNotEmpty,
      several: outgoing.alsoTo.isNotEmpty,
      adds: outgoing.join != null,
    );
    if (leftOut != null) {
      outgoing.problem = leftOut;
      return _notify();
    }
    try {
      await _upload(outgoing);
    } catch (error) {
      if (outgoing.isPlain && _noAnswer(error)) {
        outgoing
          ..waiting = true
          ..unconfirmed = false;
        _sendLater();
        return _notify();
      }
      outgoing.problem = 'The files could not be sent. Try again.';
      return _notify();
    }
    if (outgoing.join case final join?) {
      final added = await openAgents.follow(join);
      if (added == null) {
        outgoing.problem =
            openAgents.error ??
            'The Agent could not be added. It may be closed.';
        return _notify();
      }
      outgoing.join = null;
      outgoing.target = (
        bot: false,
        id: added.assignmentId!,
        name: outgoing.target!.name,
      );
    }
    // A further message for work on another computer.
    final elsewhere = switch (outgoing.target) {
      (bot: false, :final id, name: _) =>
        worker(id)?.remote != null ? id : null,
      _ => null,
    };
    if (outgoing.isPlain) {
      // Written down before it leaves, so a restart cannot send it twice.
      outgoing.unconfirmed = true;
      _keepWaiting();
    }
    try {
      final remote = outgoing.remote;
      Future<ManagementRoomMessage?> post(bool confirmed) =>
          client.postRoomMessage(
            id: outgoing.id,
            projectId: outgoing.projectId,
            workspaceId: outgoing.workspaceId,
            text: outgoing.text,
            target: outgoing.target,
            alsoTo: outgoing.alsoTo,
            replyTo: outgoing.replyTo,
            attachments: outgoing.attachments,
            undo: undoes ?? false,
            confirmed: confirmed,
          );
      Future<ManagementRoomMessage?> further() async {
        ManagementRoomMessage? stored;
        final sent = await _confirmed(
          elsewhere!,
          ManagementPeerOrder.send,
          (confirmed) async => stored = await post(confirmed),
        );
        if (!sent) throw const _NotConfirmed();
        return stored;
      }

      final stored = await (remote != null
          ? client.startRemoteRoomWorker(
              choice: outgoing.choice,
              id: outgoing.id,
              start: remote,
              text: outgoing.text,
              attachments: outgoing.attachments,
            )
          : elsewhere != null
          ? further()
          : startIn == null
          ? post(false)
          : client.startRoomWorker(
              id: outgoing.id,
              projectId: outgoing.projectId,
              workspaceId: startIn,
              profileId: outgoing.target!.id,
              text: outgoing.text,
              choice: outgoing.choice,
              attachments: outgoing.attachments,
            ));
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
        if (_project != null) await _loadMessages();
      } else if (_shows(stored) && _loaded) {
        _messages = [
          for (final message in _messages)
            if (message.id != stored.id) message,
          stored,
        ]..sort((a, b) => a.sequence.compareTo(b.sequence));
      }
      _outgoing.remove(outgoing);
      _unanswered = 0;
      if (!_disposed && _project != null) unawaited(_loadMessages());
    } on _NotConfirmed {
      // The words stay, and Retry asks again.
      outgoing.unconfirmed = false;
      outgoing.problem =
          'Not sent. Someone on the other computer is in charge of this work.';
    } catch (error) {
      // Without an answer of the Host it is not known whether it arrived.
      outgoing.unconfirmed =
          outgoing.isPlain && (_offline || managementHostReason(error) == null);
      if (outgoing.isPlain && _noAnswer(error)) {
        _sendLater();
        return _notify();
      }
      outgoing.problem = elsewhere != null
          ? managementHostReason(error) ?? 'The message could not be sent to the other computer. Try again.'
          : outgoing.remote != null
          ? managementHostReason(error) ??
                'The work could not be sent to the other computer. Try again.'
          : startIn == null
          ? 'The message could not be sent. The recipient may be gone.'
          : outgoing.choice == (model: null, effort: null)
          ? 'The Agent could not start. The worktree may be in use.'
          : 'The Agent could not start. The worktree may be in use, or the Agent does not take this model or thinking level.';
    }
    _notify();
  }

  /// Takes a message that was never handed to the Host out of the queue, to
  /// be written again. Null once it may have left.
  ManagementRoomOutgoing? takeWaiting(String id) {
    final taken = _outgoing
        .where((each) => each.id == id && each.waiting && !each.unconfirmed)
        .firstOrNull;
    if (taken == null) return null;
    _outgoing.remove(taken);
    _keepWaiting();
    _notify();
    return taken;
  }

  /// Drops a message that could not be sent.
  void discard(ManagementRoomMessage message) {
    _outgoing.removeWhere((outgoing) => outgoing.id == message.id);
    _keepWaiting();
    _notify();
  }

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

  /// False while it has not reached the Host. Offline it waits and then leaves
  /// by itself, unless it agrees to an action, which needs the Host now.
  Future<bool> answer(
    ManagementRoomMessage message,
    List<List<int>> choices, [
    List<String?> own = const [],
  ]) async {
    final ManagementWaitingAnswer answer = (
      id: const Uuid().v4(),
      questionId: message.id,
      choices: choices,
      own: own,
    );
    final queues = !managementNeedsHostNow(message.question);
    if (queues && (_offline || _forbidden)) {
      if (_forbidden) return false;
      _answers[message.id] = answer;
      _keepWaiting();
      _notify();
      return false;
    }
    var waits = false;
    final sent = await _act(
      () async {
        try {
          await _postAnswer(answer);
        } catch (error) {
          if (!queues || !_noAnswer(error)) rethrow;
          // It may have arrived, which is looked up before it is sent again.
          waits = true;
          _answers[message.id] = answer;
          _keepWaiting();
          _sendLater();
        }
      },
      'The answer could not be sent. The question may be closed.',
      reasons: true,
    );
    return sent && !waits;
  }

  Future<void> _postAnswer(ManagementWaitingAnswer answer) =>
      client.answerRoomQuestion(
        id: answer.id,
        questionId: answer.questionId,
        choices: answer.choices,
        own: answer.own,
      );

  /// Looks first whether the question is still asked: it may have been
  /// answered, withdrawn or replaced meanwhile.
  Future<void> _sendAnswer(ManagementWaitingAnswer answer) async {
    final question = answer.questionId;
    if (_disposed || _offline || _forbidden) return;
    if (_answers[question]?.id != answer.id) return;
    String? notice;
    try {
      final asked = showsRelations ? (await look(question))?.question : null;
      if (showsRelations && (asked == null || !asked.open)) {
        // It arrived before, and only the reply was lost.
        if (asked?.answeredBy?.id != answer.id) {
          notice = switch (asked == null
              ? ManagementRoomQuestionState.closed
              : ManagementRoomQuestionState.of(asked)) {
            ManagementRoomQuestionState.answered =>
              'The question was already answered. Your answer was not sent.',
            ManagementRoomQuestionState.withdrawn =>
              'The question was withdrawn. Your answer was not sent.',
            ManagementRoomQuestionState.replaced => 'The question was replaced by a new one. Your answer was not sent.',
            _ => 'The question is closed. Your answer was not sent.',
          };
        }
      } else {
        // Taken back while it was looked up.
        if (_answers[question]?.id != answer.id) return;
        await _postAnswer(answer);
      }
    } catch (error) {
      // Without a word of the Host it stays and is tried after the next
      // reconnect.
      notice = managementHostReason(error);
      if (notice == null) return _sendLater();
    }
    if (_disposed) return;
    _answers.remove(question);
    if (notice != null) {
      _answerNotice = notice;
      onLost?.call();
    }
    _keepWaiting();
    refresh();
    _notify();
  }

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

  Future<bool> dismiss(ManagementRoomMessage message, String text) => _act(
    () => client.dismissRoomQuestion(
      id: const Uuid().v4(),
      questionId: message.id,
      text: text,
    ),
    'The question could not be closed. It may be closed already.',
    reasons: true,
  );

  Future<bool> resolveBotCreation(
    ManagementRoomMessage message,
    bool approved,
  ) => _act(
    () => client.resolveBotCreationQuestion(
      id: const Uuid().v4(),
      questionId: message.id,
      approved: approved,
    ),
    'The Bot preview could not be resolved. Check the settings and try again.',
    reasons: true,
  );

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

  final _takingBack = <String>{};

  bool isTakingBack(String worker) => _takingBack.contains(worker);

  Future<bool> takeBackRemote(ManagementAssignment item) async {
    if (!_takingBack.add(item.id)) return false;
    _notify();
    try {
      return await _peerOrder(
        () => client.takeBackRemoteWork(item.id),
        'The work could not be taken back. Try again.',
      );
    } finally {
      _takingBack.remove(item.id);
      _notify();
    }
  }

  Future<bool> takeOverPeer(ManagementAssignment item) => _peerOrder(
    () => client.takeOverPeerWork(item.id),
    'The work could not be taken over. Try again.',
  );
  Future<bool> handBackPeer(ManagementAssignment item) => _peerOrder(
    () => client.handBackPeerWork(item.id),
    'The work could not be handed back. Try again.',
  );
  Future<bool> askLeadForPeer(ManagementAssignment item) => _peerOrder(
    () => client.askLeadForPeerWork(item.id),
    'The lead could not be asked. Try again.',
  );

  Future<bool> _peerOrder(Future<void> Function() send, String failure) async {
    final done = await _act(send, failure, reasons: true);
    if (!_disposed && _project != null) await _loadMessages();
    return done;
  }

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
    for (final outgoing in _outgoing) {
      if (outgoing.id != message.id) continue;
      if (outgoing.problem != null) _send(outgoing);
      return true;
    }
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

  final _accepting = <String>{};
  final _notAccepted = <String, String>{};

  bool isAccepting(String worker) => _accepting.contains(worker);

  /// Why it could not be marked as done. It belongs to the card, because the
  /// line above the composer may be far from it.
  String? notAccepted(String worker) =>
      _notAccepted[worker] ?? this.worker(worker)?.leadCheckProblem;

  /// Whether the user can end this report, or ask the lead to check it. A
  /// phone cannot end work at an older Host.
  bool canFinish(ManagementAssignment item, {required bool decides}) =>
      switch (item.remote) {
        final remote? => remote.canAccept,
        null =>
          item.waitsForUser &&
              (item.leadCheck != null || decides || offers('accept')),
      };

  /// What the button of a report does. With a lead nothing is accepted by it:
  /// the lead is asked to check the result.
  Future<bool> finish(ManagementAssignment item) async {
    if (!_accepting.add(item.id)) return false;
    _notAccepted.remove(item.id);
    _notify();
    try {
      if (item.leadCheck != null) {
        await client.askLeadToCheck(item.id);
      } else {
        return await _confirmed(
          item.id,
          ManagementPeerOrder.accept,
          (confirmed) => client.acceptRoomWork(
            item.id,
            managementMarkedDone,
            confirmed: confirmed,
          ),
        );
      }
      return true;
    } catch (error) {
      _notAccepted[item.id] =
          managementHostReason(error) ??
          (item.remote != null
              ? 'The work could not be accepted on the other computer. Try again.'
              : item.leadCheck == null
              ? 'The work could not be marked as done. Its state may have changed.'
              : 'The lead could not be asked. Try again.');
      return false;
    } finally {
      // What the card showed may have been old, also when it worked.
      if (!_disposed && _project != null) await _loadMessages();
      _accepting.remove(item.id);
      _notify();
    }
  }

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
  Future<bool> stop(ManagementAssignment item) => _act(
    () => _confirmed(
      item.id,
      ManagementPeerOrder.stop,
      (confirmed) => client.stopRoomWork(item.id, confirmed: confirmed),
    ),
    item.remote != null
        ? 'The other computer could not be asked to stop it. Try again.'
        : item.workerBotId == null
        ? 'The worker could not be stopped. Open its Terminal to check it.'
        : 'The answer could not be stopped. Try again.',
    reasons: item.remote != null,
  );

  Future<bool> checkRemote(ManagementAssignment item) => _act(
    () => client.checkRemoteWork(item.id),
    'The other computer could not be asked. Try again.',
    reasons: true,
  );

  /// Answers on their way, and those the Host took but has not caught up with.
  final _decided = <String>{};
  String? _asking;

  /// The one request to show, and how many there are. The one that was shown
  /// before stays, so that none takes the place of another below the pointer.
  ManagementRoomAsked? get asked {
    final all = <ManagementRoomAsked>[
      if (lead case final bot?)
        if (bot.approval case final asked?)
          if (!_decided.contains(asked.key))
            (key: asked.key, lead: bot, worker: null, count: 0),
      if (offers('approvals'))
        for (final worker in workers)
          if (worker.approval case final asked?)
            if (!_decided.contains(asked.id))
              (key: asked.id, lead: null, worker: worker, count: 0),
    ];
    final shown =
        all.where((one) => one.key == _asking).firstOrNull ?? all.firstOrNull;
    _asking = shown?.key;
    return shown == null
        ? null
        : (
            key: shown.key,
            lead: shown.lead,
            worker: shown.worker,
            count: all.length,
          );
  }

  Future<bool> _answer(String key, Future<Object?> Function() send) async {
    if (!_decided.add(key)) return false;
    _notify();
    final saved = await _act(
      () async => await send(),
      'The answer was not given. The Agent may ask for something else now.',
    );
    if (!saved) _decided.remove(key);
    refresh();
    _notify();
    return saved;
  }

  /// Gives the lead one of the [ManagementLeadApproval.permission] options.
  /// Null cancels its request.
  Future<bool> decideLead(ManagementLeadApproval asked, String? option) =>
      _answer(
        asked.key,
        () => client.permission(asked.scope, asked.turnId, asked.id, option),
      );

  Future<bool> decide(ManagementAssignment item, {required bool allow}) async {
    final asked = item.approval;
    if (asked == null) return false;
    return _answer(
      asked.id,
      () => client.answerWorkerApproval(
        assignmentId: item.id,
        approvalId: asked.id,
        allow: allow,
      ),
    );
  }

  final _changing = <String>{};

  /// Whether an Agent is being closed or opened right now.
  bool isChanging(String worker) => _changing.contains(worker);

  Future<bool> _change(
    ManagementAssignment item,
    Future<void> Function() action,
    String failure,
  ) async {
    if (!_changing.add(item.id)) return false;
    final done = await _act(action, failure);
    _changing.remove(item.id);
    refresh();
    _notify();
    return done;
  }

  /// The last closed Agent, when it left something uncommitted behind.
  ({String name, ManagementRoomClosing closing})? get leftBehind => _leftBehind;
  ({String name, ManagementRoomClosing closing})? _leftBehind;

  void forgetLeftBehind() {
    if (_leftBehind == null) return;
    _leftBehind = null;
    _notify();
  }

  /// Null when it failed. Not closed means that the user has to confirm.
  Future<ManagementRoomClosing?> close(
    ManagementAssignment item, {
    bool confirmed = false,
  }) async {
    ManagementRoomClosing? answer;
    _leftBehind = null;
    await _change(item, () async {
      final closing = answer = await client.closeRoomWorker(
        item.id,
        confirmed: confirmed,
      );
      if (closing.closed && (closing.changes > 0 || closing.unsure)) {
        _leftBehind = (name: item.profileName, closing: closing);
      }
    }, 'The Agent could not be closed. Open its Terminal to check it.');
    return answer;
  }

  Future<bool> reopen(ManagementAssignment item) => _change(
    item,
    () => client.reopenRoomWorker(item.id),
    'The Agent could not be opened again. Its worktree may be in use.',
  );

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
  List<ManagementLeadTodo> get todos => _state?.todos ?? const [];

  Future<bool> moveTodo(String id, int order) => _act(() async {
    await client.saveLeadTodo(id: id, order: order);
    refresh();
  }, 'Could not update the todo list. Try again.');

  Future<bool> toggleTodoStatus(ManagementLeadTodo todo) => _act(() async {
    final next = todo.status == ManagementLeadTodoStatus.completed
        ? ManagementLeadTodoStatus.pending
        : ManagementLeadTodoStatus.completed;
    await client.saveLeadTodo(id: todo.id, status: next);
    refresh();
  }, 'Could not update the todo list. Try again.');

  Future<bool> deleteTodo(String id) => _act(() async {
    await client.deleteLeadTodo(id);
    refresh();
  }, 'Could not update the todo list. Try again.');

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
    _leadAgain?.cancel();
    _finishedAgain?.cancel();
    _tryAgain?.cancel();
    _sendAgain?.cancel();
    unawaited(_changes.cancel());
    openAgents.dispose();
    super.dispose();
  }
}
