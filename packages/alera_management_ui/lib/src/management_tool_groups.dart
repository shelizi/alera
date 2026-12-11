import 'package:alera_management/alera_management.dart';

typedef ManagementHistoryRange = ({int start, int end});

// Bound each expanded group so a long history never builds every tool card
// in one widget. Unknown, failed and cancelled statuses remain standalone.
const _maxCompletedGroup = 24;

String? _completedGeneration(ManagementMessage message) {
  final tool = message.tool;
  if (tool == null ||
      tool.status != 'completed' ||
      tool.statuses.any(
        (s) => s != 'pending' && s != 'in_progress' && s != 'completed',
      )) {
    return null;
  }
  final separator = tool.key.indexOf(':');
  return separator > 0 ? tool.key.substring(0, separator) : null;
}

/// Display-only ranges of consecutive completed calls. Every original row
/// appears exactly once; non-tool rows, other generations and exceptional
/// calls are hard boundaries. No change to storage or permission handling.
List<ManagementHistoryRange> managementHistoryRows(
  List<ManagementMessage> messages,
) {
  final rows = <ManagementHistoryRange>[];
  var start = 0;
  while (start < messages.length) {
    var end = start + 1;
    final generation = _completedGeneration(messages[start]);
    if (generation != null) {
      while (end < messages.length &&
          end - start < _maxCompletedGroup &&
          _completedGeneration(messages[end]) == generation) {
        end++;
      }
    }
    rows.add((start: start, end: end));
    start = end;
  }
  return rows;
}
