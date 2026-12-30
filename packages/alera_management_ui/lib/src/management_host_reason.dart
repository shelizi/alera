import 'management_file_problem.dart';

/// Why the Host refused a request, or null when nobody should read it: errors
/// of the connection, of files and of the database say nothing to the user.
String? managementHostReason(Object error) {
  if (error is! StateError) return null;
  final text = error.message.trim();
  // It begins with the name of a file, which may be in any script.
  if (managementFileProblem(text) case (_, final name)?) {
    return name.contains(RegExp(r'[/\\]')) ? null : text;
  }
  final sentence = RegExp(r'^[A-Z][^\n\\]{0,300}$').hasMatch(text);
  final inside = RegExp(
    r'://|:/| /|::|database|sqlite|os error|\(code:|panicked|socket|host error|runtime error|client is',
    caseSensitive: false,
  ).hasMatch(text);
  return sentence && !inside ? text : null;
}
