import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/foundation.dart';
import 'package:uuid/uuid.dart';

/// Follows the group chats and the one on screen. The Host announces every
/// change, so nothing is polled.
class ManagementRoomsController extends ChangeNotifier {
  /// [changes] names a project whose group changed, or null when any may have.
  ManagementRoomsController(this.client, Stream<String?> changes) {
    _changes = changes.listen((project) {
      _supported = true;
      unawaited(_loadRooms());
      if (_room != null && (project == null || isLobby || project == _room)) {
        unawaited(_loadMessages());
      }
    }, onError: (Object _) {});
    unawaited(_loadRooms());
  }

  /// A phone gets a new one with every connection.
  ManagementAgentClient client;
  late final StreamSubscription<String?> _changes;
  List<ManagementRoom> _rooms = const [];
  List<ManagementBot> _bots = const [];
  String? _room;
  String? _worktree;
  int _epoch = 0;
  List<ManagementRoomMessage> _messages = const [];
  Map<String, ManagementAssignment> _workers = const {};
  Set<String> _reachable = const {};
  Map<(String, String), String> _chats = const {};
  List<ManagementRoomStartAgent> _agents = const [];
  List<ManagementRoomStartWorktree> _startWorktrees = const [];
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

  /// A message whose request failed keeps its ID, so sending it again cannot
  /// store it twice.
  ({String id, String text, String? target, String? replyTo, String? startIn})?
  _unsent;

  /// False for a Host without groups.
  bool get supported => _supported;
  List<ManagementRoom> get rooms => _rooms;

  /// The project of the group on screen, or empty for all of them.
  String? get roomId => _room;
  bool get isLobby => _room == '';
  ManagementRoom? get room => ofProject(_room);
  ManagementRoom? ofProject(String? id) =>
      _rooms.where((room) => room.projectId == id).firstOrNull;
  String? get worktree => _worktree;

  /// Oldest first.
  List<ManagementRoomMessage> get messages => _messages;
  bool get hasMore => _hasMore;
  bool get loaded => _loaded;
  String? get error => _error;
  ManagementAssignment? worker(String? id) => _workers[id];
  bool isReachable(String? id) => _reachable.contains(id);
  List<ManagementBot> get bots => _bots;
  ManagementRoomMessage? message(String? id) =>
      _messages.where((message) => message.id == id).firstOrNull;
  String? chatOf(String project, String bot) => _chats[(project, bot)];

  /// Worktrees of the workers in this group, for the filter.
  Map<String, String> get worktrees => {
    for (final worker in _workers.values)
      if (worker.projectId == _room) worker.workspaceId: worker.workspaceName,
  };

  /// Everyone who can be written to in this group.
  List<ManagementRoomTarget> get targets => [
    for (final bot in _bots)
      if (!bot.archived) (bot: true, id: bot.id, name: bot.name),
    for (final worker in _workers.values)
      if (worker.projectId == _room && _reachable.contains(worker.id))
        (bot: false, id: worker.id, name: worker.profileName),
  ];

  /// Agents that can start here, and the worktrees for them.
  List<ManagementRoomStartAgent> get agents =>
      _startWorktrees.isEmpty ? const [] : _agents;
  List<ManagementRoomStartWorktree> get startWorktrees => _startWorktrees;

  void open(String? room) {
    if (room == _room) return;
    _room = room;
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
    _workers = const {};
    _reachable = const {};
    _chats = const {};
    _agents = const [];
    _startWorktrees = const [];
    _hasMore = _loaded = _loadingOlder = false;
    _error = null;
    _notify();
    if (_room != null) unawaited(_loadMessages());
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
        final (rooms, bots) = await (client.rooms(), client.bots()).wait;
        _rooms = rooms;
        _bots = bots.bots;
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
    projectId: isLobby ? null : _room,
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
            _messagesAgain = _room != null;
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
          _reachable = page.reachable;
          _chats = page.chats;
          _agents = page.agents;
          _startWorktrees = page.worktrees;
          if (!_loaded) _error = null;
          _loaded = true;
        } catch (_) {
          if (epoch == _epoch) {
            _error = 'The group could not be loaded. Try again.';
          }
        }
        _notify();
      } while (_messagesAgain && !_disposed);
    } finally {
      _readingMessages = false;
    }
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
    final room = this.room;
    final last = _messages.lastOrNull;
    if (room == null || last == null || _worktree != null) return;
    if (room.unread == 0 || last.sequence <= room.readSequence) return;
    unawaited(
      client
          .markRoomRead(room.projectId, last.sequence)
          .then<void>((_) {}, onError: (Object _) {}),
    );
  }

  /// With [startIn], a new Agent of the profile [target] starts in that
  /// worktree and gets the text as its task.
  Future<bool> post(
    String text, {
    ManagementRoomTarget? target,
    String? replyTo,
    String? startIn,
  }) {
    final known = _unsent;
    final id =
        known != null &&
            known.text == text &&
            known.target == target?.id &&
            known.replyTo == replyTo &&
            known.startIn == startIn
        ? known.id
        : const Uuid().v4();
    _unsent = (
      id: id,
      text: text,
      target: target?.id,
      replyTo: replyTo,
      startIn: startIn,
    );
    return _act(
      () async {
        if (startIn != null) {
          await client.startRoomWorker(
            id: id,
            projectId: _room!,
            workspaceId: startIn,
            profileId: target!.id,
            text: text,
          );
          _unsent = null;
          return;
        }
        await client.postRoomMessage(
          id: id,
          projectId: _room!,
          workspaceId: _worktree,
          text: text,
          target: target,
          replyTo: replyTo,
        );
        _unsent = null;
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
  Future<bool> retry(ManagementRoomMessage message) => _act(
    () => client.retryRoomMessage(message.id),
    'The message could not be sent. The recipient may be gone.',
  );
  Future<bool> setLead(String? bot) => _act(
    () => client.setRoomLead(_room!, bot),
    'The Bot could not be changed. Try again.',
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
