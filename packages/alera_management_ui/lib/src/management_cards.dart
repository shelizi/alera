import 'dart:convert';

import 'package:alera_shared/chat_card_words.dart';

/// The `alera-card` block of a chat: what an Agent wrote, checked before it is
/// drawn. The Rust side checks the same way; `chat_card/cases.json` of
/// alera-core holds both to it. Every string is plain text.
const managementCardLanguage = 'alera-card';
const managementCardsPerMessage = 8;
const _bytes = 8 * 1024;

/// Longer blocks are not even read.
const _most = 64 * 1024;
const _short = 200;
const _long = 500;

enum ManagementCardState { ok, warn, error, none }

sealed class ManagementCardBlock {
  const ManagementCardBlock();
}

/// A card that cannot be drawn: its words, and the source on demand.
class ManagementCardFallback extends ManagementCardBlock {
  const ManagementCardFallback(this.title, this.text);
  final String? title;
  final String? text;
}

sealed class ManagementCard extends ManagementCardBlock {
  const ManagementCard(this.title);
  final String? title;
}

class ManagementTableCard extends ManagementCard {
  const ManagementTableCard(super.title, this.columns, this.rows);
  final List<String> columns;
  final List<List<String>> rows;
}

typedef ManagementProgressItem = ({
  String label,
  num value,
  ManagementCardState state,
});

class ManagementProgressCard extends ManagementCard {
  const ManagementProgressCard(super.title, this.items);
  final List<ManagementProgressItem> items;
}

typedef ManagementComparedRow = ({
  String label,
  List<String> values,
  int? best,
});

class ManagementCompareCard extends ManagementCard {
  const ManagementCompareCard(super.title, this.options, this.rows);
  final List<String> options;
  final List<ManagementComparedRow> rows;
}

typedef ManagementStat = ({
  String label,
  String value,
  String? note,
  ManagementCardState state,
});

class ManagementStatsCard extends ManagementCard {
  const ManagementStatsCard(super.title, this.items);
  final List<ManagementStat> items;
}

typedef ManagementStep = ({
  String label,
  String? detail,
  ManagementCardState state,
});

class ManagementStepsCard extends ManagementCard {
  const ManagementStepsCard(super.title, this.items);
  final List<ManagementStep> items;
}

/// How a progress value is written.
String managementPercent(num value) => value == value.roundToDouble()
    ? '${value.round()}%'
    : '${value.toStringAsFixed(1)}%';

/// Null when [source] is not a card at all, so it stays an ordinary code block.
ManagementCardBlock? readManagementCard(String source) {
  final length = utf8.encode(source).length;
  if (length > _most) return null;
  final card = readCardObject(source);
  if (card == null) return null;
  final text = _string(card['text'], _long);
  String? title;
  try {
    title = _optional(card['title'], _short);
    if (length <= _bytes && card['v'] == 1 && text != null) {
      return _card(card, title);
    }
  } on _Wrong {
    // Shown with its words only.
  }
  return ManagementCardFallback(title, text);
}

class _Wrong implements Exception {}

String? _string(Object? value, int most) =>
    value is String && value.runes.length <= most ? value : null;

String _need(Object? value, [int most = _short]) =>
    _string(value, most) ?? (throw _Wrong());

String? _optional(Object? value, int most) =>
    value == null ? null : _need(value, most);

ManagementCardState _state(Object? value) => switch (value) {
  null || 'none' => ManagementCardState.none,
  'ok' => ManagementCardState.ok,
  'warn' => ManagementCardState.warn,
  'error' => ManagementCardState.error,
  _ => throw _Wrong(),
};

/// An array of at least [least] and at most [most] entries, all of them good.
List<T> _list<T>(
  Object? value,
  int least,
  int most,
  T Function(Object?) entry,
) {
  if (value is! List<Object?> || value.length < least || value.length > most) {
    throw _Wrong();
  }
  return [for (final one in value) entry(one)];
}

Map<String, Object?> _object(Object? value) =>
    value is Map<String, Object?> ? value : throw _Wrong();

List<T> _items<T>(
  Map<String, Object?> card,
  int most,
  T Function(Map<String, Object?>) item,
) => _list(card['items'], 1, most, (value) => item(_object(value)));

ManagementCard _card(Map<String, Object?> card, String? title) {
  switch (card['type']) {
    case 'table':
      final columns = _list(card['columns'], 1, 8, _need);
      return ManagementTableCard(
        title,
        columns,
        _list(
          card['rows'],
          0,
          50,
          (row) => _list(row, columns.length, columns.length, _need),
        ),
      );
    case 'progress':
      return ManagementProgressCard(
        title,
        _items(card, 12, (item) {
          final value = item['value'];
          if (value is! num || value < 0 || value > 100) throw _Wrong();
          return (
            label: _need(item['label']),
            value: value,
            state: _state(item['state']),
          );
        }),
      );
    case 'compare':
      final options = _list(card['options'], 1, 4, _need);
      return ManagementCompareCard(
        title,
        options,
        _list(card['rows'], 1, 20, (value) {
          final row = _object(value);
          final best = row['best'];
          if (best != null &&
              (best is! num ||
                  best != best.truncateToDouble() ||
                  best < 0 ||
                  best >= options.length)) {
            throw _Wrong();
          }
          return (
            label: _need(row['label']),
            values: _list(row['values'], options.length, options.length, _need),
            best: (best as num?)?.toInt(),
          );
        }),
      );
    case 'stats':
      return ManagementStatsCard(
        title,
        _items(
          card,
          12,
          (item) => (
            label: _need(item['label']),
            value: _need(item['value']),
            note: _optional(item['note'], _short),
            state: _state(item['state']),
          ),
        ),
      );
    case 'steps':
      return ManagementStepsCard(
        title,
        _items(
          card,
          30,
          (item) => (
            label: _need(item['label']),
            detail: _optional(item['detail'], _long),
            state: _state(item['state']),
          ),
        ),
      );
    default:
      throw _Wrong();
  }
}
