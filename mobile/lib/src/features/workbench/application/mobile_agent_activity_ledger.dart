import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_activity.dart';

/// The finished turns of one Host by tab, with the changes it has not
/// confirmed yet. Those show at once, and stay over a list that was read before
/// the Host knew about them.
class MobileAgentActivityLedger {
  var _stored = <String, MobileAgentActivity>{};
  final _pending =
      <({MobileAgentActivityMark mark, List<MobileAgentTurn> turns})>[];

  void store(List<MobileAgentActivity> entries) =>
      _stored = {for (final entry in entries) entry.tabId: entry};

  void begin(MobileAgentActivityMark mark, List<MobileAgentTurn> turns) =>
      _pending.add((mark: mark, turns: turns));

  /// Ends the change that was begun with this very list of [turns]. It is
  /// undone unless it was [saved].
  void settle(
    MobileAgentActivityMark mark,
    List<MobileAgentTurn> turns, {
    required bool saved,
  }) {
    _pending.removeWhere((other) => identical(other.turns, turns));
    if (saved) _apply(_stored, mark, turns);
  }

  Map<String, MobileAgentActivity> shown() {
    final next = Map.of(_stored);
    for (final (:mark, :turns) in _pending) {
      _apply(next, mark, turns);
    }
    return Map.unmodifiable(next);
  }

  static void _apply(
    Map<String, MobileAgentActivity> entries,
    MobileAgentActivityMark mark,
    List<MobileAgentTurn> turns,
  ) {
    for (final turn in turns) {
      final entry = entries[turn.tabId];
      if (entry != null) {
        entries[turn.tabId] = entry.marked(mark, turn.finishedAt);
      }
    }
  }
}
