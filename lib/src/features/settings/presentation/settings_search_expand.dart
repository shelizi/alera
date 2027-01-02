import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:flutter/widgets.dart';

/// Whether the settings search points at one of [terms], in English or in the
/// language on screen, so that the closed row holding it should open.
///
/// [sectionWords] name the whole section and therefore open nothing.
bool settingsSearchOpens(
  BuildContext context,
  String query,
  Iterable<String> terms, {
  required String sectionWords,
}) {
  final needle = query.trim().toLowerCase();
  if (needle.length < 3 || sectionWords.toLowerCase().contains(needle)) {
    return false;
  }
  return terms.any(
    (term) =>
        term.toLowerCase().contains(needle) ||
        context.tr(term).toLowerCase().contains(needle),
  );
}
