import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/foundation.dart';

import 'management_host_reason.dart';

/// Follows the workers of the Bots on screen. The Host announces every change,
/// so nothing is polled.
class ManagementBotWorkController extends ChangeNotifier {
  /// [changes] names a Bot whose work changed, or null when anything may have.
  ManagementBotWorkController(this._client, Stream<String?> changes) {
    _changes = changes.listen((bot) {
      if (bot == null) {
        _supported = true;
        _owners.clear();
        final chat = _chat;
        _chat = null;
        if (chat != null) unawaited(showChat(chat));
        _watched.forEach(_reload);
      } else if (_watched.contains(bot)) {
        _reload(bot);
      }
    }, onError: (Object _) {});
  }

  final ManagementAgentClient _client;
  late final StreamSubscription<String?> _changes;
  final _work = <String, ManagementBotWork>{};
  final _owners = <String, String>{};
  final _reading = <String>{};
  final _again = <String>{};
  var _watched = <String>{};
  String? _chat;
  bool _supported = true;
  bool _disposed = false;
  String? _error;

  String? get error => _error;
  ManagementBotWork? ofBot(String bot) => _work[bot];
  ManagementBotWork? ofChat(String? chat) => _work[_owners[chat]];

  /// The Bot of [chat] is the only one followed from now on.
  Future<void> showChat(String? chat) async {
    if (chat == _chat || _disposed) return;
    _chat = chat;
    _error = null;
    if (chat == null || !_supported) return;
    try {
      final saved = await _client.bots();
      if (_disposed || _chat != chat) return;
      final bot = saved.bots
          .where((bot) => bot.sessionIds.contains(chat))
          .firstOrNull;
      if (bot != null) _owners[chat] = bot.id;
      watch({?bot?.id});
    } catch (_) {
      // Asked again with the next refresh of the chat.
      if (_chat == chat) _chat = null;
    }
  }

  void watch(Set<String> bots) {
    final added = bots.difference(_watched);
    _watched = bots;
    _work.removeWhere((bot, _) => !bots.contains(bot));
    added.forEach(_reload);
  }

  Future<void> _reload(String bot) async {
    if (!_supported || _disposed) return;
    if (!_reading.add(bot)) {
      _again.add(bot);
      return;
    }
    try {
      do {
        _again.remove(bot);
        final work = await _client.botWork(bot);
        if (_disposed) return;
        if (_watched.contains(bot)) _work[bot] = work;
        notifyListeners();
      } while (_again.contains(bot));
    } catch (error) {
      // An older Host does not record workers, so there is nothing to show.
      if ('$error'.contains('Unknown management')) _supported = false;
    } finally {
      _reading.remove(bot);
      _again.remove(bot);
    }
  }

  Future<void> _act(
    Future<ManagementBotWork> Function() action,
    String failure,
  ) async {
    _error = null;
    try {
      final work = await action();
      if (_watched.contains(work.botId)) _work[work.botId] = work;
    } catch (_) {
      _error = failure;
    }
    if (!_disposed) notifyListeners();
  }

  final _accepting = <String>{};
  final _notAccepted = <String, String>{};
  bool isAccepting(String worker) => _accepting.contains(worker);

  /// Why its result could not be accepted, for its card.
  String? notAccepted(String worker) => _notAccepted[worker];

  Future<void> accept(ManagementAssignment item) async {
    if (!_accepting.add(item.id)) return;
    _notAccepted.remove(item.id);
    notifyListeners();
    try {
      final work = await _client.acceptAssignment(
        item.id,
        'Accepted by the user in Alera.',
      );
      if (_watched.contains(work.botId)) _work[work.botId] = work;
    } catch (error) {
      _notAccepted[item.id] =
          managementHostReason(error) ??
          'The result could not be accepted. Its state may have changed.';
      _watched.forEach(_reload);
    }
    _accepting.remove(item.id);
    if (!_disposed) notifyListeners();
  }

  Future<void> stop(ManagementAssignment item) => _act(
    () => _client.stopAssignment(item.id),
    'The worker could not be stopped. Open its Terminal to check it.',
  );
  Future<void> setPaused(String bot, {required bool paused}) => _act(
    () => _client.setBotWorkPaused(bot, paused: paused),
    'The Bot could not be changed. Try again.',
  );

  @override
  void dispose() {
    _disposed = true;
    unawaited(_changes.cancel());
    super.dispose();
  }
}
