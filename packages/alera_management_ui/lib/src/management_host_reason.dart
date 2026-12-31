import 'package:alera_management/alera_management.dart';

import 'management_file_problem.dart';
import 'management_model_problem.dart';

/// Why the Host refused a request, or null when nobody should read it: errors
/// of the connection, of files and of the database say nothing to the user.
String? managementHostReason(Object error) {
  final said = switch (error) {
    // The user is asked about this one, which says it already.
    ManagementCodedFailure(code: 'taken_over') => null,
    ManagementUnanswered() => null,
    ManagementCodedFailure(:final message) => message,
    StateError(:final message) => message,
    _ => null,
  };
  if (said == null) return null;
  final text = said.trim();
  // It begins with the name of a file, which may be in any script.
  if (managementFileProblem(text) case (_, final name)?) {
    return name.contains(RegExp(r'[/\\]')) ? null : text;
  }
  if (managementModelProblem(text) != null) return text;
  final sentence = RegExp(r'^[A-Z][^\n\\]{0,300}$').hasMatch(text);
  final inside = RegExp(
    r'://|:/| /|::|database|sqlite|os error|\(code:|panicked|socket|host error|runtime error|client is',
    caseSensitive: false,
  ).hasMatch(text);
  return sentence && !inside ? text : null;
}
