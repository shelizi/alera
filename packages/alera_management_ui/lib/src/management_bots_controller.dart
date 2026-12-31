import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/foundation.dart';
import 'package:uuid/uuid.dart';

import 'management_available_agents.dart';

typedef ManagementBotDraft = ({
  String name,
  String purpose,
  String avatar,
  String? provider,
});

/// Edits the Bots on the Host and the conversations that belong to them. Agent
/// processes are never managed here: the Host opens them for a message and
/// closes them again when idle.
class ManagementBotsController extends ChangeNotifier {
  /// [changes] names a conversation that changed, or is null when the Bots or
  /// anything else may have.
  ManagementBotsController(
    this._client, {
    this.hostChoosesAgent = false,
    Stream<String?>? changes,
  }) {
    _changes = changes?.listen(_heard, onError: (Object _) {});
  }

  /// How often the owner calls [poll] while the list is on screen.
  static const pollEvery = Duration(seconds: 4);

  /// Of so many polls, one asks a Host that tells of changes. It finds what a
  /// lost notice left out.
  static const _quietPolls = 4;

  /// Notices of a busy Agent are read together.
  static const _apart = Duration(seconds: 1);

  static const maxBots = 100;

  final ManagementAgentClient _client;

  /// Set where the installed Agents are unknown. A Bot without its own Agent
  /// then starts with the default one of the Host.
  final bool hostChoosesAgent;

  ManagementBots _saved = const ManagementBots();
  Map<String, ManagementBotChat> _chats = const {};
  bool _loaded = false;
  bool _verified = false;
  bool _refreshing = false;
  StreamSubscription<String?>? _changes;

  /// Whether the last answers promised a notice for every change.
  bool _announced = false;
  int _polls = 0;

  /// Whether something changed after the running look was sent.
  bool _outdated = false;
  Timer? _rest;
  bool _afterRest = false;

  /// False while nobody can see the list. The owner calls [sync] when it is
  /// seen again.
  bool shown = true;
  Future<void>? _loading;

  /// Why the last try of the first load failed.
  String? _loadFailure;
  bool _disposed = false;
  String? _busyBotId;
  String? _error;
  Future<void> _tail = Future.value();

  List<ManagementBot> get _bots => _saved.bots;
  List<ManagementBot> get bots => _bots;
  List<ManagementBotSchedule> schedulesOf(String bot) => [
    for (final item in _saved.schedules)
      if (item.botId == bot) item,
  ];
  Map<String, ManagementBotChat> get chats => _chats;

  /// The lead of the group chat can neither be archived nor deleted.
  bool isLead(ManagementBot bot) => bot.id == _saved.leadId;
  bool get loaded => _loaded;
  String? get error => _error;

  /// The Bot whose chat is being prepared, for inline feedback.
  String? get busyBotId => _busyBotId;
  bool get canAdd => _loaded && _bots.length < maxBots;

  @override
  void dispose() {
    _disposed = true;
    _rest?.cancel();
    unawaited(_changes?.cancel());
    super.dispose();
  }

  void _notify() {
    if (!_disposed) notifyListeners();
  }

  void clearError() {
    if (_error == null) return;
    _error = null;
    _notify();
  }

  /// Profile edits run one at a time so none is lost to an older snapshot.
  Future<T?> _serial<T>(
    Future<T> Function() action,
    String failure, {
    String? botId,
  }) {
    final result = _tail.then((_) async {
      if (_disposed) return null;
      _error = null;
      _busyBotId = botId;
      _notify();
      try {
        return await action();
      } on ManagementBotProblem catch (problem) {
        _error = problem.message;
      } catch (_) {
        _error = failure;
      } finally {
        _busyBotId = null;
        _notify();
      }
      return null;
    });
    _tail = result.then((_) {});
    return result;
  }

  /// Loads because the user asked, so a failure is shown even when the same
  /// one was dismissed before.
  Future<void> load() {
    clearError();
    _loadFailure = null;
    return sync();
  }

  void _heard(String? chat) {
    if (_disposed || !shown) return;
    if (chat != null &&
        _loaded &&
        !_bots.any((bot) => bot.sessionIds.contains(chat))) {
      return;
    }
    // Anything may have been missed, such as while the Host was away.
    if (chat == null) _announced = false;
    if (_rest != null) {
      _afterRest = true;
      return;
    }
    _rest = Timer(_apart, () {
      _rest = null;
      if (!_afterRest) return;
      _afterRest = false;
      _heard(null);
    });
    if (_refreshing) {
      _outdated = true;
    } else {
      unawaited(sync());
    }
  }

  /// Called every [pollEvery]. A Host that announces changes is asked rarely.
  Future<void> poll() async {
    if (_changes != null && _announced && ++_polls < _quietPolls) return;
    await sync();
  }

  /// Brings the Bots up to date, also when they could not be loaded yet. Made
  /// for timers and new connections: the reason of a failure stays on screen
  /// until a try succeeds, and one that was dismissed does not come back.
  Future<void> sync() {
    if (_loaded) return refresh();
    if (_loading case final loading?) return loading;
    final loading = _tail.then((_) => _loadFirst());
    _tail = loading;
    return _loading = loading.whenComplete(() => _loading = null);
  }

  Future<void> _loadFirst() async {
    if (_disposed) return;
    try {
      _saved = await _client.bots();
    } catch (error) {
      final failure = '$error'.contains('Unknown management')
          ? 'The running Alera Host is older than this app. Restart Alera to use Bots.'
          : 'Could not load Bots. Nothing was changed.';
      if (failure == _loadFailure) return;
      _error = _loadFailure = failure;
      _notify();
      return;
    }
    _loaded = true;
    _error = _loadFailure = null;
    _notify();
    await refresh();
  }

  /// Updates presence only. A Host that is briefly unreachable leaves the
  /// last known rows in place instead of raising an error on a timer.
  Future<void> refresh() async {
    if (_refreshing || !_loaded || _disposed) return;
    _refreshing = true;
    _polls = 0;
    try {
      do {
        _outdated = false;
        final tail = _tail;
        final latest = await _client.bots();
        // An edit that started meanwhile already has something newer.
        final current =
            identical(tail, _tail) && latest.revision >= _saved.revision;
        if (current) {
          _saved = latest;
          _notify();
        }
        var announced = current && latest.changesAnnounced;
        if (_bots.any((bot) => bot.sessionIds.isNotEmpty)) {
          announced = await _readChats() && announced;
        }
        _announced = announced;
      } while (_outdated && !_disposed);
    } catch (_) {
      _verified = _announced = false;
    } finally {
      _refreshing = false;
    }
  }

  /// Whether the Host tells of every change of them.
  Future<bool> _readChats() async {
    final rows = await _client.sessions(includeArchived: true);
    final owned = {for (final bot in _bots) ...bot.sessionIds};
    final next = <String, ManagementBotChat>{};
    for (final row in rows) {
      final chat = ManagementBotChat.fromRow(row);
      if (chat != null && owned.contains(chat.id)) next[chat.id] = chat;
    }
    _verified = true;
    if (!mapEquals(next, _chats)) {
      _chats = next;
      _notify();
    }
    return rows.every((row) => row['changesAnnounced'] == true);
  }

  ManagementBot _find(String id) => _bots.firstWhere(
    (bot) => bot.id == id,
    orElse: () => throw const ManagementBotProblem('This Bot was removed.'),
  );

  /// Applies one change. When another app saved first, the change is applied
  /// once more to its result instead of overwriting it.
  Future<void> _save(
    List<ManagementBot> Function(List<ManagementBot> bots) change,
  ) async {
    try {
      _saved = await _client.saveBots(_saved.revision, change(_bots));
    } catch (error) {
      final text = '$error';
      if (!text.contains('Bots changed elsewhere') &&
          !text.contains('management_bots_revision_conflict')) {
        rethrow;
      }
      _saved = await _client.bots();
      _saved = await _client.saveBots(_saved.revision, change(_bots));
    }
    _notify();
  }

  Future<ManagementBot> _update(
    String id,
    ManagementBot Function(ManagementBot bot) change,
  ) async {
    await _save((bots) {
      _find(id);
      return [for (final bot in bots) bot.id == id ? change(bot) : bot];
    });
    return _find(id);
  }

  /// The default Agent of the user comes first when it can be used.
  Future<List<String>> availableProviders() =>
      managementAvailableAgents(_client);

  /// Creates the Bot together with its own Home and returns the Home ID.
  Future<String?> create(ManagementBotDraft draft) => _serial(
    () async {
      final home = const Uuid().v4();
      final bot = ManagementBot(
        id: const Uuid().v4(),
        name: draft.name.trim(),
        purpose: draft.purpose.trim(),
        avatar: draft.avatar,
        provider: draft.provider,
        // Reserved before the request, so an interrupted creation continues
        // with the same conversation when the Bot is opened.
        sessionIds: [home],
        ownSessionIds: [home],
        sharesPurpose: true,
      );
      await _save((bots) => [bot, ...bots]);
      return _prepareChat(bot, bot.sessionIds.first);
    },
    'The Bot was saved, but its chat is not ready yet. Select the Bot to try again.',
  );

  Future<bool> edit(String id, ManagementBotDraft draft) async =>
      await _serial(() async {
        await _update(
          id,
          (bot) => bot.copyWith(
            name: draft.name.trim(),
            purpose: draft.purpose.trim(),
            avatar: draft.avatar,
            provider: draft.provider,
            sharesPurpose: true,
          ),
        );
        return true;
      }, 'Could not save the Bot.') ??
      false;

  /// Opens Home, creating it when the Bot does not have one yet.
  Future<String?> openHome(String id) => _serial(
    () async {
      var bot = _find(id);
      if (bot.sessionIds.isEmpty) {
        final home = const Uuid().v4();
        bot = await _update(id, (bot) => _withChat(bot, home));
      }
      return _prepareChat(bot, bot.homeSessionId!);
    },
    'Could not open the chat. Select the Bot to try again.',
    botId: id,
  );

  Future<String?> openChat(String id, String chat) => _serial(
    () => _prepareChat(_find(id), chat),
    'Could not open the chat. Select the Bot to try again.',
    botId: id,
  );

  Future<String?> newChat(String id) => _serial(
    () async {
      final chat = const Uuid().v4();
      final next = await _update(id, (bot) => _withChat(bot, chat));
      return _prepareChat(next, chat, title: 'New session');
    },
    'Could not open the chat. Select the Bot to try again.',
    botId: id,
  );

  static ManagementBot _withChat(ManagementBot bot, String chat) =>
      bot.copyWith(
        sessionIds: [...bot.sessionIds, chat],
        ownSessionIds: [...bot.ownSessionIds, chat],
      );

  /// Returns the exact conversation, never a substitute. A reserved ID that
  /// the Host has not seen is created under that same ID.
  Future<String> _prepareChat(
    ManagementBot bot,
    String id, {
    String? title,
  }) async {
    if (!bot.sessionIds.contains(id)) {
      throw const ManagementBotProblem('This chat was removed.');
    }
    await _readChats();
    final known = _chats[id];
    if (known == null) {
      final provider = await _providerFor(bot);
      final result = await _client.createBotSession(
        id: id,
        botId: bot.id,
        provider: provider,
        title: title,
      );
      final created = ManagementBotChat.fromRow(result);
      if (created?.id != id) {
        throw const FormatException('Management session identity mismatch.');
      }
      _chats = {..._chats, id: created!};
      _notify();
    } else if (known.archived && !bot.archived) {
      await _setChat(known, archived: false);
    }
    return id;
  }

  Future<String?> _providerFor(ManagementBot bot) async {
    if (hostChoosesAgent) return bot.provider;
    final available = await availableProviders();
    final chosen = bot.provider;
    if (chosen != null) {
      if (available.contains(chosen)) return chosen;
      throw const ManagementBotProblem(
        'The Agent of this Bot is not available on this computer. Edit the Bot to choose another.',
      );
    }
    if (available.isEmpty) {
      throw const ManagementBotProblem(
        'No Agent is ready to use. Install and sign in to one first.',
      );
    }
    return available.first;
  }

  Future<void> _setChat(
    ManagementBotChat chat, {
    String? title,
    bool? archived,
  }) async {
    final result = await _client.updateSession(
      id: chat.id,
      revision: chat.revision,
      title: title ?? chat.title,
      pinned: chat.pinned,
      archived: archived ?? chat.archived,
    );
    final updated = ManagementBotChat.fromRow(result);
    if (updated == null || updated.id != chat.id) {
      throw const FormatException('Management session identity mismatch.');
    }
    _chats = {..._chats, chat.id: updated};
    _notify();
  }

  Future<void> renameChat(String chat, String title) => _serial(() async {
    await _readChats();
    final known = _chats[chat];
    if (known == null) {
      throw const ManagementBotProblem('This chat was removed.');
    }
    final bot = _bots.where((bot) => bot.homeSessionId == chat).firstOrNull;
    if (bot != null) {
      // The main chat has no name of its own.
      await _update(bot.id, (bot) => bot.copyWith(name: title.trim()));
      await _readChats();
      return;
    }
    await _setChat(known, title: title.trim());
  }, 'Could not rename the chat.');

  /// Archives on the Host first, so a failure never orphans a conversation.
  Future<void> removeChat(String id, String chat) => _serial(() async {
    final bot = _find(id);
    await _readChats();
    await _archiveOnHost(bot, [chat]);
    await _update(
      id,
      (bot) => bot.copyWith(
        sessionIds: [...bot.sessionIds]..remove(chat),
        ownSessionIds: [...bot.ownSessionIds]..remove(chat),
        worktreesBySession: {...bot.worktreesBySession}..remove(chat),
      ),
    );
  }, 'Could not remove the chat. Wait for its current reply, then try again.');

  /// Conversations that were only linked to the Bot stay as they are.
  Future<void> _archiveOnHost(ManagementBot bot, Iterable<String> ids) async {
    for (final id in ids.where(bot.ownSessionIds.contains)) {
      final known = _chats[id];
      if (known != null && !known.archived) {
        await _setChat(known, archived: true);
      }
    }
  }

  Future<void> remove(String id) => _serial(
    () async {
      final bot = _find(id);
      if (bot.sessionIds.isNotEmpty) await _readChats();
      await _archiveOnHost(bot, bot.sessionIds);
      await _save(
        (bots) => [
          for (final item in bots)
            if (item.id != id) item,
        ],
      );
    },
    'Could not delete the Bot. Wait for its current reply, then try again.',
    botId: id,
  );

  Future<void> setArchived(String id, {required bool archived}) =>
      _serial(() async {
        await _update(id, (bot) => bot.copyWith(archived: archived));
      }, 'Could not change the Bot archive state.');

  /// Answers the one-time question for a Bot saved by an earlier version.
  Future<void> setSharesPurpose(String id, {required bool shares}) =>
      _serial(() async {
        await _update(id, (bot) => bot.copyWith(sharesPurpose: shares));
      }, 'Could not save the Bot.');

  Future<void> setPinned(String id, {required bool pinned}) =>
      _serial(() async {
        await _update(id, (bot) => bot.copyWith(pinned: pinned));
      }, 'Could not save the Bot.');

  /// Moves a Bot directly before [target], or last when it is null.
  Future<void> reorder(String id, String? target) => _serial(() async {
    if (id == target) return;
    final moved = _find(id);
    await _save((bots) {
      final next = [
        for (final bot in bots)
          if (bot.id != id) bot,
      ];
      final index = target == null
          ? next.length
          : next.indexWhere((bot) => bot.id == target);
      return next..insert(index < 0 ? next.length : index, moved);
    });
  }, 'Could not save the Bot.');

  Future<void> setWorktree(
    String id,
    String chat,
    ManagementBotWorktree? target,
  ) => _serial(() async {
    await _update(id, (bot) {
      final targets = {...bot.worktreesBySession};
      if (target == null) {
        targets.remove(chat);
      } else {
        targets[chat] = target;
      }
      return bot.copyWith(worktreesBySession: targets);
    });
  }, 'Could not save the worktree destination.');

  /// Continues the chat with another Agent, which reads what was said so far.
  Future<bool> switchAgent(String chat, String provider) async =>
      await _serial(
        () async {
          await _readChats();
          final known = _chats[chat];
          if (known == null) {
            throw const ManagementBotProblem('This chat was removed.');
          }
          final updated = ManagementBotChat.fromRow(
            await _client.switchAgent(
              id: chat,
              revision: known.revision,
              provider: provider,
            ),
          );
          if (updated?.id != chat) {
            throw const FormatException(
              'Management session identity mismatch.',
            );
          }
          _chats = {..._chats, chat: updated!};
          return true;
        },
        'Could not change the Agent. Wait for its current reply, then try again.',
      ) ??
      false;

  Future<bool> _schedule(
    Future<ManagementBots> Function() action,
    String failure,
  ) async =>
      await _serial(() async {
        _saved = await action();
        return true;
      }, failure) ??
      false;

  Future<bool> saveSchedule(ManagementBotSchedule item, {bool? enabled}) =>
      _schedule(
        () => _client.saveBotSchedule(item, enabled: enabled),
        'Could not save the schedule. Choose a valid time in the future.',
      );

  Future<bool> deleteSchedule(String id) => _schedule(
    () => _client.deleteBotSchedule(id),
    'Could not delete the schedule.',
  );

  Future<bool> runSchedule(String id) => _schedule(
    () => _client.runBotSchedule(id),
    'Could not start the schedule. It may already be running.',
  );

  void report(String message) {
    _error = message;
    _notify();
  }

  @visibleForTesting
  bool get verified => _verified;
}

/// A problem whose message is already written for the user.
final class ManagementBotProblem implements Exception {
  const ManagementBotProblem(this.message);
  final String message;
}
