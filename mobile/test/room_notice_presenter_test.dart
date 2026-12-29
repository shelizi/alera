import 'package:alera_mobile/src/features/background_notices/application/room_notice_presenter.dart';
import 'package:alera_mobile/src/features/background_notices/domain/background_notice_settings.dart';
import 'package:alera_mobile/src/features/background_notices/domain/room_notice.dart';
import 'package:flutter/widgets.dart' show Locale;
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_notice_phone.dart';

RoomNotice notice(
  int sequence,
  RoomNoticeKind kind, {
  String? about,
  bool settled = false,
}) => RoomNotice(
  sequence: sequence,
  kind: kind,
  messageId: 'message-$sequence',
  about: about ?? 'work-$sequence',
  authorName: 'Claude',
  title: 'Fix the login',
  text: '**Done**, see `main.dart`.',
  settled: settled,
);

RoomNoticePage page(List<RoomNotice> items, {int earlier = 0}) =>
    RoomNoticePage(latest: items.last.sequence, items: items, earlier: earlier);

void main() {
  late FakeNoticePhone phone;
  late BackgroundNoticeSettings settings;
  var seen = false;

  RoomNoticePresenter presenter() => RoomNoticePresenter(
    board: phone,
    settings: () => settings,
    locale: () => const Locale('en'),
    isLocked: phone.isLocked,
    isSeen: (_) => seen,
  );
  setUp(() {
    phone = FakeNoticePhone();
    settings = const BackgroundNoticeSettings(enabled: true);
    seen = false;
  });

  test('says who did what and leads to that message', () async {
    await presenter().receive('host', 'runtime', page([notice(4, .failed)]));
    final shown = phone.posted.single;
    expect(shown.title, 'Claude failed');
    expect(shown.body, 'Fix the login\nDone, see main.dart.');
    expect(shown.intent.runtimeId, 'runtime');
    expect(shown.intent.eventKind.name, 'roomNotice');
    expect(shown.intent.messageId, 'message-4');
  });

  test('a later notice of the same work replaces the earlier one', () async {
    final told = presenter();
    await told.receive(
      'host',
      'runtime',
      page([notice(1, .question, about: 'work')]),
    );
    await told.receive(
      'host',
      'runtime',
      page([notice(2, .done, about: 'work')]),
    );
    expect(phone.posted, hasLength(2));
    expect(phone.visible.values.single.title, 'Claude finished');
  });

  test('skips what is settled, unwanted or on the screen', () async {
    settings = settings.copyWith(replies: false);
    await presenter().receive(
      'host',
      'runtime',
      page([notice(1, .done, settled: true), notice(2, .reply)]),
    );
    seen = true;
    await presenter().receive('host', 'runtime', page([notice(3, .question)]));
    expect(phone.posted, isEmpty);
  });

  test('many at once become one that leads to the open question', () async {
    await presenter().receive(
      'host',
      'runtime',
      page([
        notice(1, .done),
        notice(2, .question),
        notice(3, .reply),
        notice(4, .done),
      ], earlier: 9),
    );
    final shown = phone.posted.single;
    expect(shown.title, '4+ new messages in Alera');
    expect(shown.body, '1 waiting for your answer, 2 finished, 1 replies');
    expect(shown.intent.messageId, 'message-2');
  });

  test('a locked phone never shows what was said', () async {
    final told = presenter();
    phone.locked = true;
    await told.receive('host', 'runtime', page([notice(1, .reply)]));
    expect(phone.posted.single.body, 'Open Alera to read it.');

    phone.locked = false;
    await told.lockChanged(false);
    expect(phone.posted.last.body, contains('Fix the login'));
    expect(phone.posted.last.quiet, isTrue);
    await told.lockChanged(true);
    expect(phone.posted.last.body, 'Open Alera to read it.');

    // What was swiped away does not come back.
    phone.visible.clear();
    final before = phone.posted.length;
    await told.lockChanged(false);
    expect(phone.posted, hasLength(before));
  });

  test('a locked phone shows the text when the user wants that', () async {
    settings = settings.copyWith(textWhenLocked: true);
    phone.locked = true;
    await presenter().receive('host', 'runtime', page([notice(1, .reply)]));
    expect(phone.posted.single.body, contains('Fix the login'));
  });

  test('opening the group chat takes its notifications away', () async {
    final told = presenter();
    await told.receive('host', 'runtime', page([notice(1, .reply)]));
    await told.receive('other', 'runtime-2', page([notice(1, .reply)]));
    await told.clear('host');
    expect(phone.visible.values.single.intent.runtimeId, 'runtime-2');
  });
}
