import 'package:alera_management/alera_management.dart';

import 'management_scroll_time.dart';

/// What was said, as opposed to what only tells how a turn went.
const _said = {'user', 'notice', 'assistant', 'thought', 'tool'};

/// When the first message of a row of a Bot conversation was said.
ManagementRowStamp? managementChatStamp(Iterable<ManagementMessage> row) {
  for (final message in row) {
    if (_said.contains(message.kind)) {
      return (at: message.at, task: null, project: null);
    }
  }
  return null;
}
