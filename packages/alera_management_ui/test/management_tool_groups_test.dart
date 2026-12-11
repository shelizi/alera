import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_tool_groups.dart';
import 'package:flutter_test/flutter_test.dart';

ManagementMessage tool(String key, List<String> statuses) => ManagementMessage(
  'tool',
  key,
  tool: ManagementToolCall(
    key: key,
    id: key,
    statuses: statuses,
    updates: statuses.length,
  ),
);

void main() {
  test('completed tool groups preserve all rows and hard boundaries', () {
    final messages = [
      tool('g:1', ['completed']),
      tool('g:2', ['pending', 'in_progress', 'completed']),
      tool('g:3', ['failed']),
      tool('g:4', ['completed']),
      tool('g:5', ['failed', 'completed']),
      tool('g:6', ['pending']),
      tool('g:7', ['cancelled']),
      tool('g:8', ['unknown', 'completed']),
      tool('g:9', ['completed']),
      tool('h:1', ['completed']),
      tool('h:2', ['completed']),
      const ManagementMessage('user', 'next turn'),
      tool('h:3', ['completed']),
      tool('h:4', ['completed']),
    ];
    final ranges = managementHistoryRows(messages);
    expect(ranges.map((r) => r.end - r.start), [
      2,
      1,
      1,
      1,
      1,
      1,
      1,
      1,
      2,
      1,
      2,
    ]);
    expect([
      for (final r in ranges) ...messages.sublist(r.start, r.end),
    ], messages);
    expect(managementHistoryRows([]), isEmpty);
  });
  test('large runs remain bounded and invalid identities stay visible', () {
    final messages = [
      for (var i = 0; i < 70; i++) tool('g:$i', ['completed']),
      tool('bad', ['completed']),
      tool('bad2', ['completed']),
    ];
    expect(managementHistoryRows(messages).map((r) => r.end - r.start), [
      24,
      24,
      22,
      1,
      1,
    ]);
  });
}
