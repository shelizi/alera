import 'package:alera_management/alera_management.dart';

import 'management_host_reason.dart';

/// What the user can do about a failed request.
enum ManagementRemoteResultStep { retry, refresh, none }

typedef ManagementRemoteResultWords = ({
  String text,
  ManagementRemoteResultStep step,
});

const _unanswered =
    'The other computer could not answer. Try again in a moment.';

/// A code of the Host or of the other computer in words. [said] is shown for a
/// code this app does not know.
ManagementRemoteResultWords managementRemoteResultCode(
  String code, [
  String? said,
]) {
  const retry = ManagementRemoteResultStep.retry;
  const refresh = ManagementRemoteResultStep.refresh;
  const none = ManagementRemoteResultStep.none;
  return switch (code) {
    'results_not_supported' => (
      text: 'Alera on {name} cannot send files back yet. Update it there, then try again.',
      step: retry,
    ),
    'offline' => (
      text: '{name} is not connected. Try again when it is.',
      step: retry,
    ),
    'busy' => (
      text: 'The other computer is busy. Try again in a moment.',
      step: retry,
    ),
    'serverUnavailable' => (text: 'The server cannot be reached.', step: retry),
    'file_changed' => (
      text: 'The file changed on the other computer. Refresh the list.',
      step: refresh,
    ),
    'file_missing' => (
      text: 'The file does not exist on the other computer any more.',
      step: refresh,
    ),
    'file_too_large' => (
      text: 'Files of more than 25 MB are not sent.',
      step: none,
    ),
    'empty_file' => (text: 'The file is empty.', step: none),
    'secret_file' => (
      text: 'This may hold a secret, so it is neither shown nor sent.',
      step: none,
    ),
    'invalid_path' => (
      text: 'The file is not inside the folder of this work.',
      step: none,
    ),
    'storage_full' => (
      text: 'Received files from that computer already use 1 GB here.',
      step: none,
    ),
    'storage_unavailable' => (
      text: 'The file could not be stored here.',
      step: retry,
    ),
    'not_fetched' => (
      text: 'Get the file from the other computer first.',
      step: refresh,
    ),
    'not_approved' || 'revoked' || 'workspace_denied' || 'project_denied' => (
      text: 'The other computer does not accept work from this one any more.',
      step: none,
    ),
    'read_failed' || 'unavailable' => (text: _unanswered, step: retry),
    _ => (text: said ?? _unanswered, step: retry),
  };
}

ManagementRemoteResultWords managementRemoteResultError(Object error) =>
    switch (error) {
      ManagementCodedFailure(:final code) => managementRemoteResultCode(
        code,
        managementHostReason(error),
      ),
      _ => (
        text: managementHostReason(error) ?? _unanswered,
        step: ManagementRemoteResultStep.retry,
      ),
    };

/// Of a copy that did not arrive: a code, or a sentence of the Host.
ManagementRemoteResultWords managementRemoteCopyProblem(String problem) =>
    managementRemoteResultCode(
      problem,
      problem.contains(' ') ? managementHostReason(StateError(problem)) : null,
    );

String managementFileSize(int bytes) {
  if (bytes < 1024) return '$bytes B';
  if (bytes < 1024 * 1024) return '${(bytes / 1024).round()} KB';
  return '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MB';
}
