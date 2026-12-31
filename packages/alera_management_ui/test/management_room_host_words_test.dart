import 'package:alera_management_ui/src/management_close_question.dart';
import 'package:alera_management_ui/src/management_localizations.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

const _noAnswer = 'This turn ended without an answer.';

void main() {
  testWidgets('a turn without an answer is told in the language of the app', (
    tester,
  ) async {
    const lead = {'author': 'bot', 'authorName': 'Scout'};
    final rooms = Rooms()
      ..say(_noAnswer, more: lead)
      ..say('$_noAnswer Really.', more: lead);
    await tester.pumpWidget(
      ManagementLocaleScope(
        locale: const Locale('zh', 'TW'),
        child: rooms.panel(),
      ),
    );
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(find.textContaining('這一輪結束了，但沒有回答。'), findsOneWidget);
    // Only the exact words of the Host are its own.
    expect(find.textContaining(_noAnswer), findsOneWidget);
    await close(tester);
  });

  testWidgets('model change notices follow the app language', (tester) async {
    const lead = {'author': 'bot', 'authorName': 'Scout'};
    final rooms = Rooms()
      ..say(
        'Model change for Helper task: model claude-opus, effort high (confirmed).',
        more: lead,
      )
      ..say(
        'Model change for Pi worker: effort max (sent, unconfirmed).',
        more: lead,
      );
    await tester.pumpWidget(
      ManagementLocaleScope(
        locale: const Locale('zh', 'TW'),
        child: rooms.panel(),
      ),
    );
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(
      find.textContaining('已調整「Helper task」：模型 claude-opus, 思考程度 high（已確認）。'),
      findsOneWidget,
    );
    expect(
      find.textContaining('已調整「Pi worker」：思考程度 max（已送出，未確認）。'),
      findsOneWidget,
    );
    await close(tester);

    late BuildContext ctx;
    await tester.pumpWidget(
      ManagementLocaleScope(
        locale: const Locale('zh', 'TW'),
        child: Directionality(
          textDirection: TextDirection.ltr,
          child: Builder(
            builder: (context) {
              ctx = context;
              return const SizedBox.shrink();
            },
          ),
        ),
      ),
    );
    expect(
      managementHostWords(
        ctx,
        'Model change for ACP bot: model gpt-5 (saved for next start).',
      ),
      '已調整「ACP bot」：模型 gpt-5（已存供下次啟動使用）。',
    );
    expect(
      managementHostWords(
        ctx,
        'Model change for Codex task: model gpt-5 (failed: unsupported).',
      ),
      '已調整「Codex task」：模型 gpt-5（失敗：unsupported）。',
    );
    expect(
      managementHostWords(
        ctx,
        'The lead switched because its quota ran out.\nCodex → Claude Code',
      ),
      '組長額度已用完，已切換 Agent。\nCodex → Claude Code',
    );
    expect(
      managementHostWords(
        ctx,
        'Laptop A was revoked while 1 dispatched task is still running. Stop it or keep it running?',
      ),
      '已撤銷「Laptop A」，但仍有 1 項派出的工作在執行。要停止還是保留？',
    );
    expect(
      managementHostWords(
        ctx,
        'Work from other computers was turned off while 3 dispatched tasks are still running. Stop them or keep them running?',
      ),
      '已關閉「允許其他電腦派工」，但仍有 3 項派出的工作在執行。要停止還是保留？',
    );
    expect(
      managementCloseQuestion(ctx, 'Create Bot "Helper"?'),
      '要建立 Bot「Helper」嗎？',
    );
    expect(
      managementAsksToClose(
        'Laptop A was revoked while 2 dispatched tasks are still running. Stop them or keep them running?',
      ),
      isTrue,
    );
    for (final (words, shown) in [
      ('Create Bot "A "B""?\nAgent: codex', '要建立 Bot「A "B"」嗎？\nAgent: codex'),
      ('Bot "Helper" was created.', '已建立 Bot「Helper」。'),
      ('Bot creation for "Helper" was cancelled.', '已取消建立 Bot「Helper」。'),
      ('My Bot "Helper" was created.', 'My Bot "Helper" was created.'),
    ]) {
      expect(managementHostWords(ctx, words), shown);
    }
    expect(managementAsksToClose('Create Bot "Helper"?'), isFalse);
    expect(managementHostWords(ctx, 'Plain message.'), 'Plain message.');
  });
}
