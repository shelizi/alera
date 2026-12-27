import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_theme.dart';
import 'package:alera_web/src/features/automations/presentation/automations_page.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

class _Client({final bool supported = true})
    extends Fake
    implements MobileRuntimeClient {
  final calls = <(String, Map<String, Object?>)>[];

  @override
  bool get supportsAutomations => supported;

  @override
  Future<Object?> request(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async {
    calls.add((type, payload));
    return null;
  }

  @override
  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async {
    calls.add((type, payload));
    return {
      'items': [
        for (final (id, state) in [('nightly', 'active'), ('weekly', 'paused')])
          {'id': id, 'name': 'The $id run', 'slug': id, 'state': state},
      ],
    };
  }
}

class _Connection(final MobileRuntimeClient client) extends HostConnection {
  @override
  Future<MobileRuntimeClient> build(String runtimeId) async => client;
}

Future<void> _pump(WidgetTester tester, _Client client) async {
  tester.view
    ..physicalSize = const Size(1200, 800)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionProvider.overrideWith2((_) => _Connection(client)),
      ],
      child: MaterialApp(
        theme: buildAleraWebTheme(),
        home: const Scaffold(body: AutomationsPage(runtimeId: 'runtime')),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('automations are filtered and resumed', (tester) async {
    final client = _Client();
    await _pump(tester, client);
    expect(find.text('The nightly run'), findsOneWidget);
    expect(find.text('The weekly run'), findsOneWidget);

    await tester.enterText(find.byType(TextField), 'WEEK');
    await tester.pumpAndSettle();
    expect(find.text('The nightly run'), findsNothing);

    client.calls.clear();
    await tester.tap(find.text('Resume'));
    await tester.pumpAndSettle();
    expect(client.calls.first.$1, 'automation.resume');
    expect(client.calls.first.$2, {'id': 'weekly'});
    // What changed is read back from the Host.
    expect(client.calls.last.$1, 'automation.list');
  });

  testWidgets('an older Host is asked for nothing', (tester) async {
    final client = _Client(supported: false);
    await _pump(tester, client);
    expect(find.textContaining('Update Alera'), findsOneWidget);
    expect(client.calls, isEmpty);
  });
}
