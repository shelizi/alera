import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_web/src/app/localization/web_strings.dart';
import 'package:flutter/material.dart';

final _placeholder = RegExp(r'\{([a-zA-Z][a-zA-Z0-9]*)\}');

/// Translates text of this app, never what users or a Host wrote. English is
/// the source, and what is shown when a translation is missing.
String translateWeb(
  Locale locale,
  String source, [
  Map<String, Object?> values = const {},
]) {
  final index = managementLocaleIndex(locale);
  final text = index == null
      ? source
      : webStrings[source]?[index] ?? managementTranslate(locale, source);
  return _filled(text, values);
}

// Only once, so a value is never read as a template.
String _filled(String text, Map<String, Object?> values) => values.isEmpty
    ? text
    : text.replaceAllMapped(
        _placeholder,
        (match) => '${values[match.group(1)] ?? match.group(0)}',
      );

/// A problem to show to the user that names something.
class LocalizedError(final String source, final Map<String, Object?> values)
    extends StateError {
  this : super(_filled(source, values));
}

typedef Translate = String Function(
  String source, [
  Map<String, Object?> values,
]);

extension WebText on BuildContext {
  String tr(String source, [Map<String, Object?> values = const {}]) =>
      translateWeb(
        Localizations.maybeLocaleOf(this) ?? const Locale('en'),
        source,
        values,
      );
}

/// A label of this app in the language of the user.
class const Tr(
  final String source, {
  super.key,
  final Map<String, Object?> values = const {},
  final TextStyle? style,
  final int? maxLines,
  final TextOverflow? overflow,
  final TextAlign? textAlign,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Text(
    context.tr(source, values),
    style: style,
    maxLines: maxLines,
    overflow: overflow,
    textAlign: textAlign,
  );
}
