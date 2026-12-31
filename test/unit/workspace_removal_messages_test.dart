import 'package:alera/src/features/workbench/domain/workspace_operation_progress.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('says what a removal that stopped has left', () {
    WorkspaceOperationProgress stopped(
      WorkspaceOperationStep step, {
      bool continued = false,
    }) => WorkspaceOperationProgress(
      operation: WorkspaceOperation.remove,
      step: step,
      continued: continued,
    );

    expect(
      stopped(WorkspaceOperationStep.checking).removalLeft,
      startsWith('Nothing was deleted'),
    );
    expect(
      stopped(WorkspaceOperationStep.checking, continued: true).removalLeft,
      WorkspaceOperationStep.removingFolder.removalLeft,
    );
    for (final continued in <bool>[false, true]) {
      expect(
        stopped(
          WorkspaceOperationStep.updatingList,
          continued: continued,
        ).removalLeft,
        startsWith('The folder is deleted'),
      );
    }
  });
}
