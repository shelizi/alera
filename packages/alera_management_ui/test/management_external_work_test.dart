import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_external_work_lines.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

ManagementAssignment _work(Object? external, {String state = 'running'}) =>
    ManagementAssignment.fromJson({
      'id': 'a1',
      'title': 'Fix',
      'state': state,
      'agentType': 'external',
      'external': ?external,
    })!;

Future<void> _show(WidgetTester tester, Widget child, {double width = 360}) =>
    tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(width: width, child: child),
        ),
      ),
    );

void main() {
  test('reads work with missing, unknown and odd fields', () {
    expect(_work(null).external, isNull);
    expect(_work('later').external, isNull);
    final work = _work({
      'later': true,
      'riskPaths': ['build.rs', 3],
      'wake': {'state': 'failed'},
    }).external!;
    expect(work.number, isNull);
    expect(work.claimed, isFalse);
    expect(work.unreadMessages, 0);
    expect(work.riskPaths, ['build.rs']);
    expect(work.wake?.state, 'failed');
  });

  testWidgets('says the number, the claim, the time left and risky files', (
    tester,
  ) async {
    final now = DateTime.utc(2027, 1, 1, 10);
    await _show(
      tester,
      ManagementExternalWorkLines(
        _work({
          'number': 12,
          'agentName': 'Dot',
          'claimed': true,
          'leaseExpiresAt': '2027-01-01T10:25:00Z',
          'unreadMessages': 2,
          'riskPaths': ['build.rs', 'Cargo.toml', 'makefile', 'a.sh', 'b.ps1'],
        }),
        now: () => now,
      ),
    );
    expect(
      find.text('#12 · Dot · Claimed · Unread by the Agent: 2'),
      findsOneWidget,
    );
    expect(
      find.text('Taken back if there is no activity for 25 min.'),
      findsOneWidget,
    );
    expect(
      find.textContaining('build.rs, Cargo.toml, makefile, +2'),
      findsOneWidget,
    );
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('waits to be claimed without counting down', (tester) async {
    await _show(
      tester,
      ManagementExternalWorkLines(_work({'number': 3}, state: 'preparing')),
    );
    expect(find.text('#3 · Waiting To Be Claimed'), findsOneWidget);
    expect(find.textContaining('Taken back'), findsNothing);
  });

  testWidgets('tells a wake on its way and risks still being read', (
    tester,
  ) async {
    await _show(
      tester,
      ManagementExternalWorkLines(
        _work({
          'wake': {'state': 'queued'},
          'riskPathsPending': true,
        }, state: 'preparing'),
      ),
    );
    expect(find.text('Sending the wake message…'), findsOneWidget);
    expect(find.text('Still checking which files it changed…'), findsOneWidget);
    await _show(
      tester,
      ManagementExternalWorkLines(
        _work({
          'wake': {'state': 'skipped'},
        }, state: 'preparing'),
      ),
    );
    expect(find.textContaining('wake message'), findsNothing);
  });

  testWidgets('a lease that ran out waits to be claimed again', (tester) async {
    await _show(
      tester,
      ManagementExternalWorkLines(
        _work({
          'number': 3,
          'claimed': true,
          'leaseExpiresAt': '2027-01-01T10:00:00Z',
          'wake': {'state': 'failed'},
        }),
        now: () => DateTime.utc(2027, 1, 1, 10, 1),
      ),
    );
    expect(find.text('#3 · Waiting To Be Claimed'), findsOneWidget);
    expect(find.textContaining('wake message'), findsOneWidget);
    expect(find.textContaining('Taken back'), findsNothing);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('copies the sentence the Host gives', (tester) async {
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied = (call.arguments as Map<Object?, Object?>)['text'] as String?;
        }
        return null;
      },
    );
    final asked = <String>[];
    final client = ManagementAgentClient((type, payload, timeout) async {
      asked.add(type);
      return {'command': '【接續】工作 #3'};
    });
    await _show(
      tester,
      ManagementDispatchNowButton(
        command: () => client.dispatchExternalNow('a1'),
        touch: false,
      ),
    );
    await tester.tap(find.text('Dispatch Now'));
    await tester.pump();
    expect(asked, ['external.dispatchNow']);
    expect(copied, '【接續】工作 #3');
    expect(find.text('Copied, Paste It To The Agent'), findsOneWidget);
    await tester.pump(const Duration(seconds: 5));
    expect(find.text('Dispatch Now'), findsOneWidget);
  });
}
