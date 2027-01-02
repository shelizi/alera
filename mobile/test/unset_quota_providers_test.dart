import 'package:alera_mobile/src/features/quotas/domain/quota_snapshot.dart';
import 'package:alera_mobile/src/features/quotas/presentation/unset_quota_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  QuotaSnapshot snapshot(
    String provider, {
    bool notSetUp = false,
    List<Object?> windows = const <Object?>[],
  }) => QuotaSnapshot.fromJson(<String, Object?>{
    'provider': provider,
    'status': 'unavailable',
    'error': '$provider is not signed in',
    'notSetUp': notSetUp,
    'windows': windows,
  });

  test('only a never set up account with nothing to show is folded', () {
    expect(snapshot('devin', notSetUp: true).isUnset, isTrue);
    expect(snapshot('devin').isUnset, isFalse);
    expect(
      snapshot(
        'devin',
        notSetUp: true,
        windows: <Object?>[
          <String, Object?>{'label': 'Weekly', 'usedPercent': 100},
        ],
      ).isUnset,
      isFalse,
    );
  });

  testWidgets('names the folded providers once opened', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: UnsetQuotaProviders(
            unset: <QuotaSnapshot>[
              snapshot('devin', notSetUp: true),
              snapshot('grok', notSetUp: true),
            ],
          ),
        ),
      ),
    );

    expect(find.text('Other providers: 2'), findsOneWidget);
    expect(find.text('devin is not signed in'), findsNothing);

    await tester.tap(find.text('Other providers: 2'));
    await tester.pumpAndSettle();

    expect(find.text('devin is not signed in'), findsOneWidget);
  });
}
