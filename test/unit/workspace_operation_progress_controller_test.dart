import 'dart:async';

import 'package:alera/src/features/workbench/application/workspace_operation_progress_controller.dart';
import 'package:alera/src/features/workbench/domain/workspace_operation_progress.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

final class _Host implements RuntimeHostClient {
  final events = StreamController<RuntimeHostEvent>.broadcast(sync: true);

  @override
  Stream<RuntimeHostEvent> get runtimeEvents => events.stream;

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
    Duration? timeout,
  ]) async => null;

  void step(String workspaceId, String step) => events.add(
    RuntimeHostEvent('workspaceRemovalProgress', <String, Object?>{
      'workspaceId': workspaceId,
      'step': step,
    }),
  );
}

void main() {
  test('follows the steps of the host until the removal ends', () {
    final host = _Host();
    final container = ProviderContainer(
      overrides: [runtimeHostClientProvider.overrideWithValue(host)],
    );
    addTearDown(container.dispose);
    final provider = workspaceOperationProgressControllerProvider;
    final controller = container.read(provider.notifier);

    controller.beginRemoval('a');
    host.step('a', 'closingSessions');
    host.step('b', 'closingSessions');
    host.step('a', 'polishing');
    expect(container.read(provider).keys, <String>['a']);
    expect(
      container.read(provider)['a']!.step,
      WorkspaceOperationStep.closingSessions,
    );
    expect(controller.isRunning('a'), isTrue);
    expect(controller.isRunning('b'), isFalse);

    host.step('a', 'removingFolder');
    expect(
      controller.fail('a', 'in use')!.step,
      WorkspaceOperationStep.removingFolder,
    );
    host.step('a', 'updatingList');
    expect(container.read(provider)['a']!.failure, 'in use');
    expect(controller.isRunning('a'), isFalse);

    // Opening it does not hide a folder that is only partly deleted.
    controller.settle('a');
    expect(container.read(provider).keys, <String>['a']);

    // The user tries again.
    controller.beginRemoval('a');
    expect(controller.isRunning('a'), isTrue);
    // It is refused early, but the folder is still partly deleted.
    host.step('a', 'checking');
    expect(
      controller.fail('a', 'refused')!.removalLeft,
      WorkspaceOperationStep.removingFolder.removalLeft,
    );
    controller.finish('a');
    host.step('a', 'updatingList');
    expect(container.read(provider), isEmpty);
  });
}
