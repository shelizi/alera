import 'package:flutter/material.dart';

import 'management_file_problem.dart';
import 'management_model_problem.dart';
import 'management_strings.dart';

/// Shared management UI dictionary. English source strings remain wire-neutral.
int? managementLocaleIndex(Locale locale) {
  switch (locale.languageCode.toLowerCase()) {
    case 'ja':
      return 2;
    case 'zh':
      final script = locale.scriptCode?.toLowerCase();
      if (script == 'hans') return 1;
      if (script == 'hant') return 0;
      return const {
            'CN',
            'SG',
            'MY',
          }.contains(locale.countryCode?.toUpperCase())
          ? 1
          : 0;
    default:
      return null;
  }
}

String managementTranslate(
  Locale locale,
  String source, [
  Map<String, Object?> values = const {},
]) {
  final index = managementLocaleIndex(locale);
  final known = index == null ? null : managementStrings[source]?[index];
  if (index != null && known == null && values.isEmpty) {
    if (managementFileProblem(source) case (final template, final name)?) {
      return managementTranslate(locale, template, {'name': name});
    }
    if (managementModelProblem(source) case (final template, final said)?) {
      return managementTranslate(locale, template, said);
    }
  }
  final translated = known ?? source;
  if (values.isEmpty) return translated;
  // Substitute only once: user-provided text is never interpreted as a template.
  return translated.replaceAllMapped(RegExp(r'\{([a-zA-Z][a-zA-Z0-9]*)\}'), (
    match,
  ) {
    final key = match.group(1)!;
    return values.containsKey(key) ? values[key].toString() : match.group(0)!;
  });
}

Locale managementLocale(BuildContext context) =>
    context
        .dependOnInheritedWidgetOfExactType<ManagementLocaleScope>()
        ?.locale ??
    Localizations.maybeLocaleOf(context) ??
    WidgetsBinding.instance.platformDispatcher.locale;

String managementText(
  BuildContext context,
  String source, [
  Map<String, Object?> values = const {},
]) => managementTranslate(managementLocale(context), source, values);

class ManagementLocaleScope extends InheritedWidget {
  const ManagementLocaleScope({
    super.key,
    required this.locale,
    required super.child,
  });
  final Locale locale;
  @override
  bool updateShouldNotify(ManagementLocaleScope oldWidget) =>
      locale != oldWidget.locale;
}

/// Mobile has no app language selector yet. Use the device locale only for
/// the management surfaces and respond to OS language changes in place.
class ManagementSystemLocale extends StatefulWidget {
  const ManagementSystemLocale({super.key, required this.child});
  final Widget child;
  @override
  State<ManagementSystemLocale> createState() => _ManagementSystemLocaleState();
}

class _ManagementSystemLocaleState extends State<ManagementSystemLocale>
    with WidgetsBindingObserver {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void didChangeLocales(List<Locale>? locales) {
    if (mounted) setState(() {});
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ManagementLocaleScope(
    locale: WidgetsBinding.instance.platformDispatcher.locale,
    child: widget.child,
  );
}

/// Const-friendly label for static UI text. Do not pass arbitrary transcript
/// or provider/user data here.
class ManagementText extends StatelessWidget {
  const ManagementText(
    this.source, {
    super.key,
    this.values = const {},
    this.style,
    this.maxLines,
    this.overflow,
    this.textAlign,
    this.softWrap,
  });
  final String source;
  final Map<String, Object?> values;
  final TextStyle? style;
  final int? maxLines;
  final TextOverflow? overflow;
  final TextAlign? textAlign;
  final bool? softWrap;
  @override
  Widget build(BuildContext context) => Text(
    managementText(context, source, values),
    style: style,
    maxLines: maxLines,
    overflow: overflow,
    textAlign: textAlign,
    softWrap: softWrap,
  );
}
