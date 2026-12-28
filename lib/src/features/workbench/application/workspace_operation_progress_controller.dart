import 'dart:async';

import 'package:alera/src/features/workbench/domain/workspace_operation_progress.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'workspace_operation_progress_controller.g.dart';

/// The removals and sleeps in progress, by workspace id. Kept per workspace so
/// one of them never blocks work elsewhere.
@Riverpod(keepAlive: true)
class WorkspaceOperationProgressController
    extends _$WorkspaceOperationProgressController {
  @override
  Map<String, WorkspaceOperationProgress> build() {
    final subscription = ref
        .watch(runtimeHostClientProvider)
        .runtimeEvents
        .where((event) => event.name == 'workspaceRemovalProgress')
        .listen((event) {
          final id = event.payload['workspaceId'];
          final step = WorkspaceOperationStep.fromHost(event.payload['step']);
          if (id is String && step != null) advance(id, step);
        });
    ref.onDispose(() => unawaited(subscription.cancel()));
    return const <String, WorkspaceOperationProgress>{};
  }

  bool isRunning(String workspaceId) => state[workspaceId]?.isRunning ?? false;

  void begin(String workspaceId, WorkspaceOperationProgress progress) {
    state = <String, WorkspaceOperationProgress>{
      ...state,
      workspaceId: progress,
    };
  }

  /// A step that arrives after the end must not bring the row back.
  void advance(String workspaceId, WorkspaceOperationStep step) {
    final progress = state[workspaceId];
    if (progress != null && progress.isRunning) {
      begin(workspaceId, progress.at(step));
    }
  }

  /// Starts a removal, which may finish what an earlier one left.
  void beginRemoval(String workspaceId) => begin(
    workspaceId,
    WorkspaceOperationProgress(
      operation: .remove,
      step: .asked,
      continued: state[workspaceId]?.mayHaveDeletedFiles ?? false,
    ),
  );

  /// Returns the progress it stopped with.
  WorkspaceOperationProgress? fail(String workspaceId, String reason) {
    final progress = state[workspaceId];
    if (progress == null) return null;
    final failed = progress.failed(reason);
    begin(workspaceId, failed);
    return failed;
  }

  void finish(String workspaceId) {
    state = <String, WorkspaceOperationProgress>{...state}..remove(workspaceId);
  }

  /// The user went on with this workspace instead of trying again. A removal
  /// that already touched the folder keeps its warning.
  void settle(String workspaceId) {
    final progress = state[workspaceId];
    if (progress != null &&
        !progress.isRunning &&
        !progress.mayHaveDeletedFiles) {
      finish(workspaceId);
    }
  }
}
