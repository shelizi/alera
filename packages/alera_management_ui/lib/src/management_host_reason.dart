/// Why the Host refused a request, or null when nobody should read it: errors
/// of the connection, of files and of the database say nothing to the user.
String? managementHostReason(Object error) {
  if (error is! StateError) return null;
  final text = error.message.trim();
  final sentence = RegExp(r'^[A-Z][^\n\\]{0,300}$').hasMatch(text);
  final inside = RegExp(
    r'://|:/| /|::|database|sqlite|os error|\(code:|panicked|socket|host error|runtime error|client is',
    caseSensitive: false,
  ).hasMatch(text);
  return sentence && !inside ? text : null;
}
