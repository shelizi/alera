import 'dart:ui';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/management_agent/application/management_room_notice.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('an unclaimed wake leads to its work and points at Dot', () {
    final notice = ManagementRoomNotice.fromEvent(<String, Object?>{
      'kind': 'externalWaiting',
      'id': 'assignment-1:2',
      'agentName': 'Dot',
      'title': 'Fix the build',
    })!;
    expect(notice.work, 'assignment-1');

    final shown = composeManagementRoomNotification(
      notice,
      const AleraLocalizations(Locale('zh', 'TW')),
    );
    expect(shown.title, 'Dot 還沒領取工作');
    expect(shown.body, startsWith('請到 Dot 的對話'));
    expect(managementRoomNotificationWork(shown.payload), 'assignment-1');
    expect(isManagementRoomNotification(shown.payload), isTrue);
  });
}
