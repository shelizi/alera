import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:alera_mobile/src/app/localization/mobile_strings.dart';
import 'package:flutter/material.dart';

/// Translate UI source templates only, never arbitrary user text or RPC data.
/// English is the source and the fallback for not-yet-migrated screens.
String translateMobile(
  Locale locale,
  String source, [
  Map<String, Object?> values = const {},
]) {
  final resolved = resolveMobileLocale(MobileAppLanguage.system, locale);
  final index = switch ((resolved.languageCode, resolved.countryCode)) {
    ('zh', 'TW') => 0,
    ('zh', 'CN') => 1,
    ('ja', _) => 2,
    _ => null,
  };
  final translated = index == null
      ? source
      : mobileStrings[source]?[index] ?? source;
  return translated.replaceAllMapped(RegExp(r'\{([a-zA-Z][a-zA-Z0-9]*)\}'), (
    match,
  ) {
    final key = match.group(1)!;
    return values.containsKey(key) ? values[key].toString() : match.group(0)!;
  });
}

String mobileText(
  BuildContext context,
  String source, [
  Map<String, Object?> values = const {},
]) => translateMobile(
  Localizations.maybeLocaleOf(context) ?? const Locale('en'),
  source,
  values,
);

/// Const-friendly label; depends on Localizations so existing routes rebuild
/// when language changes without recreating their navigation or agent state.
class MobileText extends StatelessWidget {
  const MobileText(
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
    mobileText(context, source, values),
    style: style,
    maxLines: maxLines,
    overflow: overflow,
    textAlign: textAlign,
    softWrap: softWrap,
  );
}
