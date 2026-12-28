import 'dart:async';

import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/agent_alerts.dart';
import 'package:alera_web/src/features/workbench/domain/agent_alert.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Which system notifications about Agents this browser shows.
class const AgentAlertSettings({super.key}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final choice = ref.watch(agentAlertChoicesProvider);
    Future<void> choose(AgentAlertChoice next) async {
      final allowed = await ref
          .read(agentAlertChoicesProvider.notifier)
          .choose(next);
      if (!allowed && context.mounted) {
        showError(
          context,
          StateError(
            'This browser does not let Alera show notifications. '
            'Allow them in its settings for this site.',
          ),
        );
      }
    }

    return Column(
      children: [
        SwitchListTile(
          contentPadding: EdgeInsets.zero,
          title: const Tr('Agent Needs You'),
          subtitle: const Tr(
            'When an agent waits for input, is blocked, or ends without a report.',
          ),
          value: choice.needsYou,
          onChanged: (on) =>
              unawaited(choose(.new(needsYou: on, finished: choice.finished))),
        ),
        SwitchListTile(
          contentPadding: EdgeInsets.zero,
          title: const Tr('Agent Finished'),
          subtitle: const Tr(
            'Shown only while Alera is open and you look elsewhere.',
          ),
          value: choice.finished,
          onChanged: (on) =>
              unawaited(choose(.new(needsYou: choice.needsYou, finished: on))),
        ),
      ],
    );
  }
}
