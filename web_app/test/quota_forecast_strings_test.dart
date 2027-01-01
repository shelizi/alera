import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('the conclusions of a forecast are translated', () {
    const locale = Locale.fromSubtags(
      languageCode: 'zh',
      scriptCode: 'Hant',
      countryCode: 'TW',
    );
    for (final source in <String>[
      'At this pace it runs out around {date}, {span} before the reset',
      'Enough until the reset, with about {percent}% left',
      'Not enough data to estimate yet',
    ]) {
      expect(translateWeb(locale, source), isNot(source), reason: source);
    }
  });
}
