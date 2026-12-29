import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/quotas/application/agent_quotas.dart';
import 'package:alera_web/src/features/quotas/presentation/quota_bar.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

class _Reading extends AgentQuotas {
  @override
  Future<List<QuotaSnapshot>?> build(String runtimeId) =>
      Completer<Never>().future;
}

class _Layouts implements WorkbenchLayoutStore {
  @override
  String? read() => null;
  @override
  void write(String layout) {}
}

void main() {
  testWidgets('reading the quotas draws a few frames a second', (tester) async {
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          agentQuotasProvider('host').overrideWith(_Reading.new),
          workbenchLayoutStoreProvider.overrideWithValue(_Layouts()),
        ],
        child: const MaterialApp(
          home: Scaffold(body: QuotaBar(runtimeId: 'host')),
        ),
      ),
    );
    await tester.pump(const Duration(seconds: 1));
    expect(find.byType(ManagementSpinner), findsOneWidget);
    // A ticker asks for the next frame at once, this waits for its timer.
    expect(tester.binding.hasScheduledFrame, isFalse);
    var frames = 0;
    for (var i = 0; i < 100; i++) {
      await tester.pump(const Duration(milliseconds: 10));
      if (tester.binding.hasScheduledFrame) frames++;
    }
    expect(frames, lessThanOrEqualTo(6));
    await tester.pumpWidget(const SizedBox());
  });
}
