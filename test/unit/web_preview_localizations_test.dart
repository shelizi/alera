import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('the web preview is translated', () {
    const keys = <String>[
      'Address',
      'Forward',
      'Open Source',
      'Open in Default Browser',
      'Preview in Alera',
      'New Web Preview',
      'Web Address Or HTML File',
      'Open',
      'Enter a web address or an HTML file of this workspace.',
      'Could not change the address of this tab.',
      'Could not open the default browser.',
      'Could not open the preview.',
      'This tab names nothing Alera can show. Enter another address.',
      'This workspace has no such HTML file.',
      'Not opened, because this is no HTML file of this workspace.',
      'Preview Unavailable',
      'Alera cannot show web pages inside a tab on this system. Open the page in your default browser instead.',
      'The Microsoft Edge WebView2 Runtime is not installed on this computer. Install it from Microsoft, or open the page in your default browser.',
      'The browser component of the system could not start. Open the page in your default browser instead.',
      'The Page Stopped',
      'Page Not Loaded',
      'Reload it, or open it in your default browser.',
    ];
    for (final locale in const [
      Locale('zh', 'TW'),
      Locale('zh', 'CN'),
      Locale('ja', 'JP'),
    ]) {
      final localizations = AleraLocalizations(locale);
      for (final key in keys) {
        expect(
          localizations.translate(key),
          isNot(key),
          reason: '$locale $key',
        );
      }
    }
  });
}
