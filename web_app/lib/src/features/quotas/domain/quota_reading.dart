import 'package:alera_mobile/remote_client.dart';

enum QuotaLevel { unknown, failed, low, middling, plenty }

/// One value of a quota as the status bar shows it, with the desktop's short
/// names.
class const QuotaReading({
  required final String short,
  required final String label,
  required final String value,

  /// Null when only an amount is known.
  required final double? remaining,
  required final DateTime? resetsAt,
  required final String? resetDescription,
});

/// Identifies one account of a provider among the pinned quotas.
String quotaKey(QuotaSnapshot snapshot) =>
    '${snapshot.provider}:${snapshot.accountId}';

int unsetProviderCount(List<QuotaSnapshot> unset) =>
    unset.map((snapshot) => snapshot.provider).toSet().length;

/// The account, where a provider can have more than one.
String? quotaAccountLabel(QuotaSnapshot snapshot, List<QuotaSnapshot> all) {
  if (snapshot.provider == 'opencode') {
    return snapshot.accountId == 'go' ? 'Go' : 'Zen';
  }
  final accounts = all.where((other) => other.provider == snapshot.provider);
  if (accounts.length < 2) return null;
  final name = snapshot.displayName.trim();
  return name.isEmpty || snapshot.accountId == 'default' ? 'Default' : name;
}

QuotaLevel quotaLevel(QuotaSnapshot snapshot, double? remaining) =>
    switch (snapshot.status) {
      'error' || 'unavailable' => .failed,
      'stale' => .unknown,
      _ when remaining == null => .unknown,
      _ when remaining < 20 => .low,
      _ when remaining < 50 => .middling,
      _ => .plenty,
    };

List<QuotaReading> quotaReadings(QuotaSnapshot snapshot) {
  final provider = snapshot.provider;
  final readings = [
    for (final (meter, bucket) in [
      for (final meter in snapshot.windows) (meter, false),
      for (final meter in snapshot.buckets) (meter, true),
    ])
      (
        quotaMeterReadingOrder(provider, meter.label),
        QuotaReading(
          short: _short(provider, meter.label, bucket: bucket),
          label: quotaMeterDisplayLabel(provider, meter.label),
          value: '${meter.remainingPercent.round()}%',
          remaining: meter.remainingPercent,
          resetsAt: meter.resetsAt,
          resetDescription: meter.resetDescription,
        ),
      ),
    for (final amount in snapshot.amounts) (20, _amount(provider, amount)),
  ];
  // Sorting is not stable by itself.
  final order = [for (var i = 0; i < readings.length; i++) i]
    ..sort((a, b) {
      final byOrder = readings[a].$1.compareTo(readings[b].$1);
      return byOrder != 0 ? byOrder : a.compareTo(b);
    });
  return [for (final index in order) readings[index].$2];
}

QuotaReading _amount(String provider, QuotaAmount amount) {
  final label = amount.label.trim().toLowerCase();
  // Earlier Hosts call the same thing usage credits.
  final extra =
      provider == 'claude' &&
      (label == 'extra usage' || label == 'usage credits');
  final limit = amount.limitAmount;
  final left = !extra
      ? null
      : amount.remainingAmount ??
            (limit == null || amount.spentAmount == null
                ? null
                : (limit - amount.spentAmount!).clamp(0, limit).toDouble());
  final shown = extra
      ? left
      : amount.spentAmount ?? amount.remainingAmount ?? limit;
  return QuotaReading(
    short: extra ? 'Extra' : _window(amount.label),
    label: extra ? 'Extra Usage' : amount.label,
    value: shown == null ? '-' : _money(shown, amount.currency),
    remaining: left == null || limit == null || limit <= 0
        ? null
        : (left / limit * 100).clamp(0, 100).toDouble(),
    resetsAt: amount.resetsAt,
    resetDescription: amount.resetDescription,
  );
}

String _money(double value, String currency) => switch (currency) {
  'USD' => 'US\$${value.toStringAsFixed(2)}',
  'credits' => '${value.toStringAsFixed(2)} credits',
  _ => '$currency ${value.toStringAsFixed(2)}',
};

String _short(String provider, String label, {required bool bucket}) {
  final lower = label.toLowerCase();
  if (provider == 'claude' && lower.contains('fable')) return 'Fable';
  if (!bucket) return _window(label);
  return switch (provider) {
    'antigravity' =>
      '${lower.contains('gemini') ? 'G' : 'C/G'}·${_window(label)}',
    'zai' when lower.contains('mcp') => 'MCP',
    'minimax' => '${_model(label)}·${_window(label)}',
    _ => _window(label),
  };
}

String _model(String label) {
  final name = label
      .replaceFirst(RegExp(r'\s+Weekly$', caseSensitive: false), '')
      .replaceFirst(RegExp('^MiniMax-', caseSensitive: false), '')
      .trim();
  return switch (name.toLowerCase()) {
    'general' => 'G',
    'video' => 'V',
    _ when name.length <= 6 => name,
    _ =>
      RegExp(
            r'M\d+(?:\.\d+)*',
            caseSensitive: false,
          ).firstMatch(name)?.group(0) ??
          name.substring(0, 6),
  };
}

String _window(String label) {
  final lower = label.toLowerCase();
  if (lower.contains('5 hour') || lower.contains('5h')) return '5H';
  if (lower.contains('week')) return 'W';
  if (lower.contains('month')) return 'M';
  if (lower.contains('daily') || lower.contains('day')) return 'D';
  return label.length <= 4 ? label.toUpperCase() : 'Q';
}

/// How long until [at], such as 1d 2h 3m. Null once it has passed.
String? timeUntil(DateTime at, DateTime now) {
  final left = at.difference(now);
  if (left.isNegative) return null;
  final minutes = left.inMinutes % 60;
  return [
    if (left.inDays > 0) '${left.inDays}d',
    if (left.inHours > 0) '${left.inHours % 24}h',
    '${minutes}m',
  ].join(' ');
}
