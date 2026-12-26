import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_activity.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_activity_ledger.dart';
import 'package:flutter_test/flutter_test.dart';

const _done = MobileAgentActivity(
  tabId: 'tab',
  sessionId: 'session',
  agentType: 'codex',
  finishedAt: 100,
);

void main() {
  test('a change shows at once and stays over an older list', () {
    final ledger = MobileAgentActivityLedger()..store([_done]);
    final turns = [_done.turn];
    ledger.begin(MobileAgentActivityMark.read, turns);
    expect(ledger.shown()['tab']!.unread, isFalse);
    ledger.store([_done]);
    expect(ledger.shown()['tab']!.unread, isFalse);
  });

  test('a change the Host refused is undone, and a saved one stays', () {
    final ledger = MobileAgentActivityLedger()..store([_done]);
    for (final saved in [false, true]) {
      final turns = [_done.turn];
      ledger
        ..begin(MobileAgentActivityMark.read, turns)
        ..settle(MobileAgentActivityMark.read, turns, saved: saved);
      expect(ledger.shown()['tab']!.unread, !saved);
    }
  });

  test('a turn that is not listed is not made up', () {
    final ledger = MobileAgentActivityLedger()
      ..begin(MobileAgentActivityMark.clear, [_done.turn]);
    expect(ledger.shown(), isEmpty);
  });
}
