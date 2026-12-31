import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/background_notices/domain/room_notice.dart';
import 'package:alera_shared/chat_card_words.dart';
import 'package:flutter/widgets.dart' show Locale;

const _longestText = 240;

/// Who did what. Never what was said.
String roomNoticeTitle(Locale locale, RoomNotice notice) => translateMobile(
  locale,
  switch (notice.kind) {
    .done => '{name} finished',
    .failed => '{name} failed',
    .question => '{name} is waiting for your answer',
    .reply => '{name} replied',
  },
  {'name': notice.authorName},
);

/// What was said, as plain text.
String roomNoticeText(Locale locale, RoomNotice notice) {
  final said = chatCardWords(notice.text)
      .replaceAll(RegExp(r'^\s{0,3}#{1,6}\s+', multiLine: true), '')
      .replaceAll('**', '')
      .replaceAll('`', '')
      .replaceAll(RegExp(r'\s+'), ' ')
      .trim();
  final all = [
    if (notice.title?.trim() case final title? when title.isNotEmpty) title,
    if (said.isNotEmpty && said != notice.title?.trim()) said,
  ].join('\n');
  if (all.isEmpty) return hiddenRoomNoticeText(locale);
  final runes = all.runes;
  return runes.length <= _longestText
      ? all
      : '${String.fromCharCodes(runes.take(_longestText))}...';
}

String hiddenRoomNoticeText(Locale locale) =>
    translateMobile(locale, 'Open Alera to read it.');

/// One line for many, with how many there are of each kind.
String roomNoticeCounts(Locale locale, List<RoomNotice> notices) => [
  for (final (kind, source) in const [
    (RoomNoticeKind.question, '{count} waiting for your answer'),
    (RoomNoticeKind.failed, '{count} failed'),
    (RoomNoticeKind.done, '{count} finished'),
    (RoomNoticeKind.reply, '{count} replies'),
  ])
    if (notices.where((notice) => notice.kind == kind).length case final count
        when count > 0)
      translateMobile(locale, source, {'count': count}),
].join(translateMobile(locale, ', '));
