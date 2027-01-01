import 'package:alera_mobile/src/features/workbench/application/sidebar_reload_tally.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('writes one line for each interval with the causes of the reads', () {
    var now = DateTime(2027);
    final tally = SidebarReloadTally(clock: () => now);
    expect(tally.loaded(tally.started('a'), workspaces: 3, agents: 1), isNull);
    tally.noted('a', 'agentPresenceChanged');
    tally.noted('a', 'agentPresenceChanged');
    tally.noted('b', 'projectsChanged');
    now = now.add(SidebarReloadTally.interval);
    expect(
      tally.loaded(tally.started('a'), workspaces: 2, agents: 4),
      'sidebar reloads seconds=300 reloads=2 '
      'reasons=agentPresenceChanged:1,direct:1 workspaces=3 agents=4',
    );
    expect(tally.loaded(tally.started('b'), workspaces: 1, agents: 0), isNull);
  });
}
