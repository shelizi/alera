/// Returns the message used by both surfaces for a history-edit phase.
String historyEditStatusMessage(String phase) => switch (phase) {
  'interrupting' => 'Waiting for Codex to confirm the active turn stopped.',
  'rollingBack' => 'Replacing the conversation history.',
  'rolledBack' ||
  'resending' => 'Sending the corrected message. The queue remains paused.',
  'resendFailed' =>
    'History was replaced, but the correction was not accepted. Retry keeps the corrected history.',
  'uncertain' =>
    'The operation result is uncertain. Check delivery before retrying; it will not be resent automatically.',
  _ => 'The message could not be edited.',
};

/// Returns the retry action label for a history-edit phase.
String historyEditStatusRetryLabel(String phase) =>
    phase == 'uncertain' ? 'Check Delivery' : 'Retry Correction';
