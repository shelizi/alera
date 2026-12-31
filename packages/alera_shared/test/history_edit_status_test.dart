import 'package:alera_shared/history_edit_status.dart';
import 'package:test/test.dart';

void main() {
  test('selects the message for each history edit phase', () {
    expect(
      historyEditStatusMessage('interrupting'),
      'Waiting for Codex to confirm the active turn stopped.',
    );
    expect(
      historyEditStatusMessage('rollingBack'),
      'Replacing the conversation history.',
    );
    expect(
      historyEditStatusMessage('rolledBack'),
      'Sending the corrected message. The queue remains paused.',
    );
    expect(
      historyEditStatusMessage('resending'),
      'Sending the corrected message. The queue remains paused.',
    );
    expect(
      historyEditStatusMessage('resendFailed'),
      'History was replaced, but the correction was not accepted. Retry keeps the corrected history.',
    );
    expect(
      historyEditStatusMessage('uncertain'),
      'The operation result is uncertain. Check delivery before retrying; it will not be resent automatically.',
    );
    expect(
      historyEditStatusMessage('unknown'),
      'The message could not be edited.',
    );
  });

  test('uses a delivery check action only for uncertain outcomes', () {
    expect(historyEditStatusRetryLabel('uncertain'), 'Check Delivery');
    expect(historyEditStatusRetryLabel('rolledBack'), 'Retry Correction');
  });
}
