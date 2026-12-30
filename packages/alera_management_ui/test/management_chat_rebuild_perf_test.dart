import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/src/management_message_rows.dart';
import 'package:alera_management_ui/src/management_text_reveal.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' show Host, chat, close, wait;

void main() {
  testWidgets(
    'measures rebuilds while streaming chunks into the last message',
    (tester) async {
      final host = Host();
      for (var i = 1; i <= 5; i++) {
        host.events.add({'kind': 'userPrompt', 'text': 'History prompt $i'});
        host.say('History answer $i.');
        host.end();
      }
      host.events.add({'kind': 'userPrompt', 'text': 'Current prompt'});
      host.phase = 'running';
      host.turn = 'turn-stream';
      host.elapsed = 500;
      host.say('Stream start');

      await tester.pumpWidget(chat(host));
      await wait(tester, 1500);
      expect(find.textContaining('Stream start'), findsOneWidget);

      var panelBuilds = 0;
      var earlierUserBuilds = 0;
      var earlierAnswerBuilds = 0;
      var lastAnswerBuilds = 0;
      var revealBuilds = 0;
      final pollsBefore = host.requests
          .where((request) => request.$1 == 'sessionStatus')
          .length;

      debugOnRebuildDirtyWidget = (element, _) {
        final widget = element.widget;
        if (widget is ManagementAgentPanel) {
          panelBuilds++;
        } else if (widget is ManagementUserBubble &&
            widget.text.startsWith('History prompt ')) {
          earlierUserBuilds++;
        } else if (widget is ManagementAnswer) {
          if (widget.text.startsWith('History answer ')) {
            earlierAnswerBuilds++;
          } else {
            lastAnswerBuilds++;
          }
        } else if (widget is ManagementTextReveal) {
          revealBuilds++;
        }
      };
      try {
        for (var chunk = 1; chunk <= 6; chunk++) {
          host.say(' chunk $chunk');
          await wait(tester, 200);
        }
        await wait(tester, 800);
      } finally {
        debugOnRebuildDirtyWidget = null;
      }

      final polls =
          host.requests
              .where((request) => request.$1 == 'sessionStatus')
              .length -
          pollsBefore;
      debugPrint(
        'PERF_STREAM: panel=$panelBuilds earlierUser=$earlierUserBuilds '
        'earlierAnswer=$earlierAnswerBuilds lastAnswer=$lastAnswerBuilds '
        'textReveal=$revealBuilds polls=$polls',
      );
      expect(panelBuilds, 0);
      expect(earlierUserBuilds, 0);
      expect(earlierAnswerBuilds, 0);
      expect(lastAnswerBuilds, 6);
      expect(find.textContaining('chunk 6'), findsOneWidget);
      await close(tester);
    },
  );

  for (final phone in [false, true]) {
    final label = phone ? 'PHONE' : 'DESKTOP';
    testWidgets('measures ready polling interval on $label', (tester) async {
      final host = Host()..say('Ready answer.');
      await tester.pumpWidget(chat(host, phone: phone));
      await wait(tester, 1500);
      expect(find.text('Ready answer.'), findsOneWidget);

      final before = host.requests
          .where((request) => request.$1 == 'sessionStatus')
          .length;
      await wait(tester, 5400);
      final polls =
          host.requests
              .where((request) => request.$1 == 'sessionStatus')
              .length -
          before;
      debugPrint('PERF_READY_POLL_$label: polls=$polls in 5400ms');
      expect(polls, greaterThanOrEqualTo(2));
      await close(tester);
    });
  }
}
