/// How far the removal or sleep of a workspace has come. Only steps that
/// really began are shown, so an older host that reports none leaves the row
/// without a step.
enum WorkspaceOperation { remove, sleep }

enum WorkspaceOperationStep {
  /// Behind other workspaces of the same request.
  waiting('Waiting'),

  /// Handed to the host, which has not reported a step.
  asked(null),
  checking('Checking'),
  closingSessions('Closing Sessions'),
  removingFolder('Removing Folder'),
  updatingList('Updating List');

  const WorkspaceOperationStep(this.label);

  final String? label;

  /// The name the host uses in `workspaceRemovalProgress`.
  static WorkspaceOperationStep? fromHost(Object? name) => switch (name) {
    'checking' => checking,
    'closingSessions' => closingSessions,
    'removingFolder' => removingFolder,
    'updatingList' => updatingList,
    _ => null,
  };

  /// What a removal that failed here has already changed.
  String get removalLeft => switch (this) {
    waiting || checking => 'Nothing was deleted or closed. You can try again.',
    asked => 'The Host did not report how far it came. Check the folder and its terminals, then try again.',
    closingSessions => 'Stopped while closing sessions: some may already be closed. The folder was not touched. You can try again.',
    removingFolder => 'Stopped while removing the folder: its sessions are closed and part of the folder may already be deleted. Try again to finish.',
    updatingList => 'The folder is deleted, but the list could not be updated. Refresh the projects.',
  };
}

class const WorkspaceOperationProgress({
  required final WorkspaceOperation operation,
  required final WorkspaceOperationStep step,

  /// This workspace and the total, when one request covers several.
  final (int, int)? place,

  /// Why it stopped. The row keeps it until the user tries again.
  final String? failure,

  /// An earlier attempt may already have deleted part of the folder.
  final bool continued = false,
}) {
  bool get isRunning => failure == null;

  bool get mayHaveDeletedFiles =>
      operation == WorkspaceOperation.remove &&
      (continued ||
          step == WorkspaceOperationStep.asked ||
          step == WorkspaceOperationStep.removingFolder);

  /// What a removal that stops here leaves behind, earlier attempts included.
  String get removalLeft =>
      continued && step != WorkspaceOperationStep.updatingList
      ? WorkspaceOperationStep.removingFolder.removalLeft
      : step.removalLeft;

  WorkspaceOperationProgress at(WorkspaceOperationStep step) =>
      WorkspaceOperationProgress(
        operation: operation,
        step: step,
        place: place,
        continued: continued,
      );

  WorkspaceOperationProgress failed(String reason) =>
      WorkspaceOperationProgress(
        operation: operation,
        step: step,
        place: place,
        continued: continued,
        failure: reason,
      );
}
