import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('merge conflict strings are localized in all shipped languages', () {
    const keys = <String>[
      'Resolve Merge Conflicts',
      'Accept Current',
      'Accept Incoming',
      'Accept Both',
      'Apply & Mark Resolved',
      'Save & Mark Resolved',
      'Complete Merge',
      'Abort Merge',
      'All Conflicts Resolved',
      'Merge in Progress',
      'Manual Edit',
      'Delete/Modify',
      'Binary',
      'Special',
    ];
    for (final key in keys) {
      expect(const AleraLocalizations(Locale('en')).translate(key), key);
      expect(
        const AleraLocalizations(Locale('zh', 'TW')).translate(key),
        isNot(key),
        reason: 'Missing zh-TW translation for "$key"',
      );
      expect(
        const AleraLocalizations(Locale('zh', 'CN')).translate(key),
        isNot(key),
        reason: 'Missing zh-CN translation for "$key"',
      );
      expect(
        const AleraLocalizations(Locale('ja', 'JP')).translate(key),
        isNot(key),
        reason: 'Missing ja-JP translation for "$key"',
      );
    }
  });
}
