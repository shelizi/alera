import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/foundation.dart';
import 'package:uuid/uuid.dart';

import 'management_available_agents.dart';

/// What a lead starts with, in the language of the user.
typedef ManagementLeadDefaults = ({String name, String instructions});

/// Follows the group chat. The Host announces every change, so nothing is
/// polled.
class ManagementRoomsController extends ChangeNotifier {
  /// [changes] names the project a changed message is about, or null when any
  /// may have changed. [agents] is needed where [client] cannot list them.
  ManagementRoomsController(
    this.client,
    Stream<String?> changes, {
    Future<List<String>> Function()? agents,
  }) : _agents = agents {
    _changes = changes.listen((project) {
      _supported = true;
      unawaited(_loadRooms());
      if (_project != null &&
          (project == null || showsAll || project == _project)) {
        unawaited(_loadMessages());
      }
    }, onError: (Object _) {});
    unawaited(_loadRooms());
  }

  /// A phone gets a new one with every connection.
  ManagementAgentClient client;
  final Future<List<String>> Function()? _agents;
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
  bool _hasMore = false;
  bool _loadingOlder = false;
  bool _loaded = false;
  bool _supported = true;
  bool _disposed = false;
  bool _readingRooms = false;
  bool _roomsAgain = false;
  bool _readingMessages = false;
  bool _messagesAgain = false;
  String? _error;
  String? _leadGoesTo;
  final _sent = <String>[];
  bool _leadOffered = false;

  /// A message whose request failed keeps its ID, so sending it again cannot
  /// store it twice.
  ({
    String id,
    String text,
    String project,
    String? target,
    String? replyTo,
    String? startIn,
  })?
  _unsent;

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

  /// The group chat has a lead from the start. Asked for only once, so a
  /// failure is not repeated with every change.
  Future<void> offerLead(ManagementLeadDefaults defaults) async {
    if (_leadOffered || !canSaveLead || lead != null) return;
    _leadOffered = true;
    final agents = await leadAgents();
    // Another app may have been faster.
    if (_disposed || lead != null) return;
    final provider = const [
      'claude',
      'codex',
    ].where(agents.contains).followedBy(agents).firstOrNull;
    if (provider != null) return switchLead(provider, defaults);
    _error = 'No Agent is ready to use. Install and sign in to one first.';
    _notify();
  }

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

  /// The caller explains a failure, because it still holds what was entered.
  Future<bool> saveLead({
    required String instructions,
    required bool asksFirst,
  }) async {
    final lead = this.lead;
    final provider = lead?.provider;
    if (lead == null || provider == null) return false;
    try {
      await client.saveRoomLead(
        name: lead.name,
        instructions: instructions,
        provider: provider,
        asksFirst: asksFirst,
      );
    } catch (_) {
      return false;
    }
    unawaited(_loadRooms());
    return true;
  }

  ManagementRoom? ofProject(String? id) =>
      _rooms.where((room) => room.projectId == id).firstOrNull;
  String? get worktree => _worktree;

  /// Oldest first.
  List<ManagementRoomMessage> get messages => _messages;
  bool get hasMore => _hasMore;

  /// What the user wrote, also when the filter hides it.
  List<String> get sentTexts {
    final loaded = [
      for (final message in _messages)
        if (message.author == ManagementRoomAuthor.user) message.text,
    ];
    return [
      for (final text in _sent)
        if (!loaded.contains(text)) text,
      ...loaded,
    ];
  }

  bool get loaded => _loaded;
  String? get error => _error;
  ManagementAssignment? worker(String? id) => _workers[id];
  bool isReachable(String? id) => _reachable.contains(id);
  List<ManagementBot> get bots => _bots;
  ManagementRoomMessage? message(String? id) =>
      _messages.where((message) => message.id == id).firstOrNull;
  String? chatOf(String project, String bot) =>
      _chats[(project, bot)] ??
      _chats.entries.where((chat) => chat.key.$2 == bot).firstOrNull?.value;

  /// Worktrees of the workers in the project shown, for the filter.
  Map<String, String> get worktrees => {
    for (final worker in _workers.values)
      if (worker.projectId == _project)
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
    _project = project;
    _worktree = null;
    _restart();
  }

  void filter(String? worktree) {
    if (worktree == _worktree) return;
    _worktree = worktree;
    _restart();
  }

  void _restart() {
    _epoch++;
    _messages = const [];
    _workers = {
      for (final worker in _state?.people.workers ?? const [])
        worker.id: worker,
    };
    _reachable = _state?.people.reachable ?? const {};
    _chats = const {};
    _hasMore = _loaded = _loadingOlder = false;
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
    _readingRooms = true;
    try {
      do {
        _roomsAgain = false;
        final ((rooms, state), bots) = await (
          client.rooms(),
          client.bots(),
        ).wait;
        _rooms = rooms;
        _state = state;
        if (state != null) {
          _workers = {
            ..._workers,
            for (final worker in state.people.workers) worker.id: worker,
          };
          _reachable = state.people.reachable;
        }
        _bots = bots.bots;
        if (_project case final shown?
            when shown.isNotEmpty && ofProject(shown) == null) {
          open('');
        }
        _notify();
      } while (_roomsAgain && !_disposed);
    } on ParallelWaitError catch (error) {
      if ('${error.errors}'.contains('Unknown management')) _supported = false;
      _notify();
    } finally {
      _readingRooms = false;
    }
  }

  Future<ManagementRoomPage> _page([int? before]) => client.roomMessages(
    projectId: showsAll ? null : _project,
    workspaceId: _worktree,
    before: before,
  );

  Future<void> _loadMessages() async {
    if (_readingMessages) {
      _messagesAgain = true;
      return;
    }
    _readingMessages = true;
    try {
      do {
        _messagesAgain = false;
        final epoch = _epoch;
        try {
          final page = await _page();
          if (_disposed || epoch != _epoch) {
            _messagesAgain = _project != null;
            continue;
          }
          final first = page.messages.firstOrNull?.sequence;
          final older = [
            if (first != null)
              for (final message in _messages)
                if (message.sequence < first) message,
          ];
          _messages = [...older, ...page.messages];
          if (older.isEmpty) _hasMore = page.hasMore;
          _workers = {
            ..._workers,
            for (final worker in page.workers) worker.id: worker,
          };
          // The page only knows the workers of the project shown.
          _reachable = {...?_state?.people.reachable, ...page.reachable};
          _chats = page.chats;
          if (!_loaded) _error = null;
          _loaded = true;
        } catch (_) {
          if (epoch == _epoch) {
            _error = 'The group chat could not be loaded. Try again.';
          }
        }
        _notify();
      } while (_messagesAgain && !_disposed);
    } finally {
      _readingMessages = false;
    }
  }

  /// Null for an older Host, which only shows answers.
  bool? get showsLive => _state?.showsLive;
  List<ManagementRoomLiveReply> get live => _state?.live ?? const [];
  Future<bool> setShowsLive({required bool live}) => _act(() async {
    await client.setRoomLiveReplies(live: live);
    await _loadRooms();
  }, 'The setting could not be changed. Try again.');

  /// False for an older Host.
  bool get showsRelations => _state?.showsRelations ?? false;
  Future<List<ManagementRoomMessage>> relations(String id) async =>
      (await client.roomRelations(id)).messages;

  /// Reads back until [id] is there. False when it is too far away, or when
  /// the filter hides it.
  Future<bool> reach(String id) async {
    for (var page = 0; page < 10; page++) {
      if (message(id) != null) return true;
      final first = _messages.firstOrNull?.sequence;
      if (!_hasMore || _disposed) return false;
      await loadOlder();
      if (_messages.firstOrNull?.sequence == first) return false;
    }
    return message(id) != null;
  }

  Future<void> loadOlder() async {
    final first = _messages.firstOrNull;
    if (!_hasMore || _loadingOlder || first == null) return;
    _loadingOlder = true;
    final epoch = _epoch;
    try {
      final page = await _page(first.sequence);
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
    } finally {
      if (epoch == _epoch) _loadingOlder = false;
    }
    _notify();
  }

  /// Remembers that everything on screen was seen.
  void markRead() {
    final last = _messages.lastOrNull;
    if (last == null || _worktree != null) return;
    final room = ofProject(_project);
    final (unread, read) = showsAll
        ? (_state?.unread ?? 0, _state?.readSequence ?? 0)
        : (room?.unread ?? 0, room?.readSequence ?? 0);
    if (unread == 0 || last.sequence <= read) return;
    unawaited(
      client
          .markRoomRead(_project!, last.sequence)
          .then<void>((_) {}, onError: (Object _) {}),
    );
  }

  /// With [startIn], a new Agent of the profile [target] starts in that
  /// worktree and gets the text as its task.
  /// What a message is about. A new Agent and a worker bring their project
  /// along. Then the [chosen] one counts, then that of the answered message,
  /// and last the one shown.
  String projectOf({
    ManagementRoomTarget? target,
    ManagementRoomMessage? reply,
    String? startIn,
    String? chosen,
  }) =>
      startWorktrees
          .where((worktree) => worktree.id == startIn)
          .firstOrNull
          ?.projectId ??
      (target == null || target.bot ? null : _workers[target.id]?.projectId) ??
      chosen ??
      reply?.projectId ??
      _project ??
      '';

  Future<bool> post(
    String text, {
    required String project,
    ManagementRoomTarget? target,
    String? replyTo,
    String? startIn,
  }) {
    final known = _unsent;
    final id =
        known != null &&
            known.text == text &&
            known.project == project &&
            known.target == target?.id &&
            known.replyTo == replyTo &&
            known.startIn == startIn
        ? known.id
        : const Uuid().v4();
    final worker = target == null || target.bot ? null : _workers[target.id];
    if (project.isEmpty && _state == null && _rooms.isNotEmpty) {
      _error = 'Choose a project first. The Host is older than this app.';
      _notify();
      return Future.value(false);
    }
    _unsent = (
      id: id,
      text: text,
      project: project,
      target: target?.id,
      replyTo: replyTo,
      startIn: startIn,
    );
    return _act(
      () async {
        if (startIn != null) {
          await client.startRoomWorker(
            id: id,
            projectId: project,
            workspaceId: startIn,
            profileId: target!.id,
            text: text,
          );
          _unsent = null;
          _sent.add(text);
          return;
        }
        await client.postRoomMessage(
          id: id,
          projectId: project,
          workspaceId: worker == null && project == _project ? _worktree : null,
          text: text,
          target: target,
          replyTo: replyTo,
        );
        _unsent = null;
        _sent.add(text);
      },
      startIn == null
          ? 'The message could not be sent. The recipient may be gone.'
          : 'The Agent could not start. The worktree may be in use.',
    );
  }

  Future<bool> cancel(ManagementRoomMessage message) => _act(
    () => client.cancelRoomMessage(message.id),
    'The message is already on its way.',
  );
  Future<bool> sendNow(ManagementRoomMessage message) => _act(
    () => client.sendRoomMessageNow(message.id),
    'The worker could not be interrupted. Its state may have changed.',
  );
  Future<bool> answer(ManagementRoomMessage message, List<List<int>> choices) =>
      _act(
        () => client.answerRoomQuestion(
          id: const Uuid().v4(),
          questionId: message.id,
          choices: choices,
        ),
        'The answer could not be sent. The question may be closed.',
      );
  Future<bool> retry(ManagementRoomMessage message) => _act(
    () => client.retryRoomMessage(message.id),
    'The message could not be sent. The recipient may be gone.',
  );
  Future<bool> accept(ManagementAssignment item) => _act(
    () => client.acceptAssignment(item.id, 'Accepted by the user in Alera.'),
    'The result could not be accepted. Its state may have changed.',
  );
  Future<bool> stop(ManagementAssignment item) => _act(
    () => client.stopAssignment(item.id),
    'The worker could not be stopped. Open its Terminal to check it.',
  );

  Future<bool> _act(FutureOr<void> Function() action, String failure) async {
    _error = null;
    try {
      await action();
      return true;
    } catch (_) {
      _error = failure;
      return false;
    } finally {
      _notify();
    }
  }

  void _notify() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    unawaited(_changes.cancel());
    super.dispose();
  }
}
