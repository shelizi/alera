import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/quotas/domain/quota_reading.dart';
import 'package:flutter_test/flutter_test.dart';

QuotaSnapshot _snapshot(
  String provider, {
  List<Map<String, Object?>> windows = const [],
  List<Map<String, Object?>> buckets = const [],
  List<Map<String, Object?>> amounts = const [],
  String status = 'ok',
}) => .fromJson({
  'provider': provider,
  'accountId': 'default',
  'displayName': '',
  'status': status,
  'updatedAt': 0,
  'windows': windows,
  'buckets': buckets,
  'amounts': amounts,
});

Map<String, Object?> _meter(String label, double used) => {
  'label': label,
  'name': label,
  'usedPercent': used,
  'remainingPercent': 100 - used,
};

List<String> _short(QuotaSnapshot snapshot) => [
  for (final reading in quotaReadings(snapshot))
    '${reading.short} ${reading.value}',
];

void main() {
  test('the status bar uses the short names of the desktop', () {
    expect(
      _short(
        _snapshot(
          'claude',
          windows: [_meter('5 hour', 25), _meter('Weekly', 90)],
        ),
      ),
      ['5H 75%', 'W 10%'],
    );
    expect(
      _short(
        _snapshot(
          'antigravity',
          buckets: [
            _meter('Gemini 5 hour', 0),
            _meter('Claude/GPT weekly', 50),
          ],
        ),
      ),
      ['G·5H 100%', 'C/G·W 50%'],
    );
  });

  test('extra usage of Claude shows what is left of the limit', () {
    final reading = quotaReadings(
      _snapshot(
        'claude',
        amounts: [
          {
            'label': 'Extra usage',
            'currency': 'USD',
            'spentAmount': 5,
            'limitAmount': 20,
          },
        ],
      ),
    ).single;
    expect(
      (reading.short, reading.value, reading.remaining),
      ('Extra', r'US$15.00', 75),
    );
  });

  test('colors follow what is left and whether it is known', () {
    final live = _snapshot('codex');
    expect(quotaLevel(live, 19), QuotaLevel.low);
    expect(quotaLevel(live, 49), QuotaLevel.middling);
    expect(quotaLevel(live, 50), QuotaLevel.plenty);
    expect(quotaLevel(live, null), QuotaLevel.unknown);
    expect(
      quotaLevel(_snapshot('codex', status: 'error'), 90),
      QuotaLevel.failed,
    );
  });

  test('a reset is given in days, hours and minutes', () {
    final now = DateTime.utc(2026);
    expect(
      timeUntil(now.add(const Duration(days: 1, hours: 2, minutes: 3)), now),
      '1d 2h 3m',
    );
    expect(timeUntil(now.add(const Duration(minutes: 5)), now), '5m');
    expect(timeUntil(now.subtract(const Duration(minutes: 5)), now), isNull);
  });
}
