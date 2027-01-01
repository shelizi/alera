import 'dart:async';

import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Whether the editor assistant acts without asking. The Host keeps it, so it
/// holds for the chat too. Hidden while a Host cannot tell.
class EditorAssistAskingRow extends ConsumerStatefulWidget {
  const EditorAssistAskingRow({super.key});

  @override
  ConsumerState<EditorAssistAskingRow> createState() =>
      _EditorAssistAskingRowState();
}

class _EditorAssistAskingRowState extends ConsumerState<EditorAssistAskingRow> {
  bool? _allows;

  @override
  void initState() {
    super.initState();
    unawaited(_ask(null));
  }

  Future<void> _ask(bool? allow) async {
    try {
      final answer = await ManagementAgentClient(
        ref.read(runtimeHostClientProvider).runtimeRequest,
      ).editorAssistant(autoAllow: allow);
      if (mounted) setState(() => _allows = answer['autoAllow'] == true);
    } catch (_) {
      // Reading fails with an older Host, which hides the switch.
      if (allow != null && mounted) {
        AleraToast.show(
          context,
          message: managementText(context, 'The setting could not be saved.'),
          tone: AleraToastTone.error,
        );
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final allows = _allows;
    if (allows == null) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: AleraTokens.space8),
      child: SwitchListTile(
        contentPadding: EdgeInsets.zero,
        title: const ManagementText('Do Not Ask Each Time'),
        subtitle: const ManagementText(
          'While this is on, the editor assistant changes files and runs '
          'commands without asking first.',
        ),
        value: allows,
        onChanged: (value) => unawaited(_ask(value)),
      ),
    );
  }
}
