import 'dart:async';
import 'dart:ui';

import 'package:alera_web/src/features/workbench/application/connection_return.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('reacts to the network coming back and to the page returning', (
    tester,
  ) async {
    final network = StreamController<void>.broadcast(sync: true);
    final seen = <String>[];
    final stop = watchConnectionReturn(
      network: network.stream,
      onReturn: () => seen.add('page'),
      onNetwork: () => seen.add('network'),
    );
    network.add(null);
    tester.binding
      ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
      ..handleAppLifecycleStateChanged(AppLifecycleState.hidden)
      ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
      ..handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    expect(seen, ['network', 'page']);
    stop();
    network.add(null);
    expect(seen, ['network', 'page']);
    unawaited(network.close());
  });
}
