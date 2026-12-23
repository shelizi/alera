import 'dart:async';

import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_bot_listing.dart';
import 'package:alera/src/features/management_agent/application/management_bot_worktree.dart';
import 'package:alera/src/features/management_agent/application/management_bots_store.dart';
import 'package:flutter/foundation.dart';
import 'package:uuid/uuid.dart';

typedef ManagementBotDraft = ({
  String name,
  String purpose,
  String avatar,
  String? provider,
});

/// Owns local Bot profiles and the conversations that belong to them. Agent
/// processes are never managed here: the Host opens them for a message and
/// closes them again when idle.
class ManagementBotsController extends ChangeNotifier {
  ManagementBotsController(this._store, this._client);

  static const maxBots = 100;

  final ManagementBotsRepository _store;
  final ManagementAgentClient _client;

  List<ManagementBot> _bots = const [];
  Map<String, ManagementBotChat> _chats = const {};
  bool _loaded = false;
  bool _verified = false;
  bool _refreshing = false;
  bool _disposed = false;
  String? _busyBotId;
  String? _error;
  Future<void> _tail = Future.value();

  List<ManagementBot> get bots => _bots;
  Map<String, ManagementBotChat> get chats => _chats;
  bool get loaded => _loaded;
  String? get error => _error;

  /// The Bot whose chat is being prepared, for inline feedback.
  String? get busyBotId => _busyBotId;
  bool get canAdd => _loaded && _bots.length < maxBots;

  @override
  void dispose() {
    _disposed = true;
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

  Future<void> load() => _serial(() async {
    if (!_loaded) {
      _bots = await _store.load();
      _loaded = true;
      _notify();
    }
    await refresh();
  }, 'Could not load local Bots. No saved data was replaced.');

  /// Updates presence only. A Host that is briefly unreachable leaves the
  /// last known rows in place instead of raising an error on a timer.
  Future<void> refresh() async {
    if (_refreshing || !_loaded || _disposed) return;
    if (_bots.every((bot) => bot.sessionIds.isEmpty)) return;
    _refreshing = true;
    try {
      await _readChats();
    } catch (_) {
      _verified = false;
    } finally {
      _refreshing = false;
    }
  }

  Future<void> _readChats() async {
    final rows = await _client.sessions(includeArchived: true);
    final owned = {for (final bot in _bots) ...bot.sessionIds};
    final next = <String, ManagementBotChat>{};
    for (final row in rows) {
      final chat = ManagementBotChat.fromRow(row);
      if (chat != null && owned.contains(chat.id)) next[chat.id] = chat;
    }
    _verified = true;
    if (mapEquals(next, _chats)) return;
    _chats = next;
    _notify();
  }

  ManagementBot _find(String id) => _bots.firstWhere(
    (bot) => bot.id == id,
    orElse: () => throw const ManagementBotProblem('This Bot was removed.'),
  );

  Future<void> _save(List<ManagementBot> next) async {
    await _store.save(next);
    _bots = List.unmodifiable(next);
    _notify();
  }

  Future<ManagementBot> _update(ManagementBot bot) async {
    await _save([for (final item in _bots) item.id == bot.id ? bot : item]);
    return bot;
  }

  /// The default Agent of the user comes first when it can be used.
  Future<List<String>> availableProviders() async {
    final rows = await _client.providers();
    final available = {
      for (final row in rows)
        if (row['available'] == true && row['provider'] is String)
          row['provider']! as String,
    }.toList()..sort();
    final chosen = (await _preferences())['defaultProvider'];
    if (available.remove(chosen)) available.insert(0, chosen! as String);
    return available;
  }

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
      await _save([bot, ..._bots]);
      return _prepareChat(bot, bot.sessionIds.first);
    },
    'The Bot was saved, but its chat is not ready yet. Select the Bot to try again.',
  );

  Future<bool> edit(String id, ManagementBotDraft draft) async =>
      await _serial(() async {
        final bot = await _update(
          _find(id).copyWith(
            name: draft.name.trim(),
            purpose: draft.purpose.trim(),
            avatar: draft.avatar,
            provider: draft.provider,
            sharesPurpose: true,
          ),
        );
        for (final chat in bot.sessionIds) {
          if (_chats.containsKey(chat)) await _instruct(bot, chat);
        }
        return true;
      }, 'Could not save the Bot.') ??
      false;

  /// Opens Home, creating it when the Bot does not have one yet.
  Future<String?> openHome(String id) => _serial(
    () async {
      var bot = _find(id);
      if (bot.sessionIds.isEmpty) {
        final home = const Uuid().v4();
        bot = await _update(
          bot.copyWith(sessionIds: [home], ownSessionIds: [home]),
        );
      }
      return _prepareChat(bot, bot.sessionIds.first);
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
      final bot = _find(id);
      final chat = const Uuid().v4();
      final next = await _update(
        bot.copyWith(
          sessionIds: [...bot.sessionIds, chat],
          ownSessionIds: [...bot.ownSessionIds, chat],
        ),
      );
      return _prepareChat(next, chat, title: 'New session');
    },
    'Could not open the chat. Select the Bot to try again.',
    botId: id,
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
      final values = await _preferences();
      final result = await _client.createSession(
        id: id,
        provider: provider,
        title: title ?? bot.name,
        mcpEnabled: values['mcpEnabled'] != false,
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
    await _instruct(bot, id);
    return id;
  }

  Future<Map<String, Object?>> _preferences() async {
    final result = await _client.preferences();
    return result['preferences'] is Map
        ? managementJson(result['preferences'])
        : const {};
  }

  Future<String> _providerFor(ManagementBot bot) async {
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

  /// A Host older than this app has no instructions. The chat still works.
  Future<void> _instruct(ManagementBot bot, String id) async {
    try {
      await _client.setInstructions(
        id: id,
        botId: bot.id,
        name: bot.name,
        purpose: bot.sharedPurpose,
      );
    } catch (_) {
      _error = 'The purpose of this Bot could not be shared with its Agent. Restart Alera and open the Bot again.';
    }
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
    await _setChat(known, title: title.trim());
  }, 'Could not rename the chat.');

  /// Archives on the Host first, so a failure never orphans a conversation.
  Future<void> removeChat(String id, String chat) => _serial(() async {
    final bot = _find(id);
    await _readChats();
    await _archiveOnHost(bot, [chat]);
    await _update(
      bot.copyWith(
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
      await _save([
        for (final item in _bots)
          if (item.id != id) item,
      ]);
    },
    'Could not delete the Bot. Wait for its current reply, then try again.',
    botId: id,
  );

  Future<void> setArchived(String id, {required bool archived}) =>
      _serial(() async {
        await _update(_find(id).copyWith(archived: archived));
      }, 'Could not change the Bot archive state.');

  /// Answers the one-time question for a Bot saved by an earlier version.
  Future<void> setSharesPurpose(String id, {required bool shares}) =>
      _serial(() async {
        await _update(_find(id).copyWith(sharesPurpose: shares));
      }, 'Could not save the Bot.');

  Future<void> setPinned(String id, {required bool pinned}) =>
      _serial(() async {
        await _update(_find(id).copyWith(pinned: pinned));
      }, 'Could not save the Bot.');

  /// Moves a Bot directly before [target], or last when it is null.
  Future<void> reorder(String id, String? target) => _serial(() async {
    if (id == target) return;
    final moved = _find(id);
    final next = [
      for (final bot in _bots)
        if (bot.id != id) bot,
    ];
    final index = target == null
        ? next.length
        : next.indexWhere((bot) => bot.id == target);
    await _save(next..insert(index < 0 ? next.length : index, moved));
  }, 'Could not save the Bot.');

  Future<void> setWorktree(
    String id,
    String chat,
    ManagementBotWorktree? target,
  ) => _serial(() async {
    final bot = _find(id);
    final targets = {...bot.worktreesBySession};
    if (target == null) {
      targets.remove(chat);
    } else {
      targets[chat] = target;
    }
    await _update(bot.copyWith(worktreesBySession: targets));
  }, 'Could not save the worktree destination.');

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
