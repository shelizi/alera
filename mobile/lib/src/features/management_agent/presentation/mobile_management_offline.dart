import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_connection.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_gate.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Stands in while access is not confirmed. Without a connection it shows what
/// was written on this phone and still waits, and nothing the Host sent: access
/// may have been taken back meanwhile.
class MobileManagementOffline extends ConsumerStatefulWidget {
  const MobileManagementOffline({
    super.key,
    required this.host,
    required this.memory,
    required this.scope,
  });
  final PairedHostProfile host;
  final ManagementSessionMemory memory;
  final MobileManagementScope scope;

  @override
  ConsumerState<MobileManagementOffline> createState() =>
      _MobileManagementOfflineState();
}

class _MobileManagementOfflineState
    extends ConsumerState<MobileManagementOffline> {
  ManagementSessionMemory get _memory => widget.memory;

  @override
  void initState() {
    super.initState();
    unawaited(
      _memory.waitingReady.then((_) {
        if (mounted) setState(() {});
      }),
    );
  }

  void _changed() {
    unawaited(_memory.saveWaiting());
    if (mounted) setState(() {});
  }

  void _remove(ManagementRoomOutgoing message) {
    _memory.roomOutgoing.remove(message);
    _changed();
  }

  void _removeAnswer(String question) {
    _memory.roomAnswers.remove(question);
    _memory.forgetRoomChoices(question);
    _changed();
  }

  Future<void> _edit(ManagementRoomOutgoing message) async {
    final messenger = ScaffoldMessenger.maybeOf(context);
    final gone = managementText(context, 'This message already left.');
    final text = await showDialog<String>(
      context: context,
      builder: (context) => _EditDialog(message: message),
    );
    if (text == null) return;
    // The connection may have come back while the dialog was open.
    final at = _memory.roomOutgoing.indexOf(message);
    if (at < 0 || !message.waiting || message.unconfirmed) {
      messenger?.showSnackBar(SnackBar(content: Text(gone)));
      return;
    }
    _memory.roomOutgoing[at] = message.withText(text);
    _changed();
  }

  @override
  Widget build(BuildContext context) {
    final connection = ref.watch(
      hostConnectionControllerProvider(widget.host.id),
    );
    final failure = connection.error;
    // Any other failure may be the Host refusing this phone.
    final reachable = failure == null || mobileManagementUnanswered(failure);
    final messages = _memory.roomOutgoing;
    final answers = _memory.roomAnswers.keys.toList();
    final waiting = messages.isNotEmpty || answers.isNotEmpty;
    if (widget.scope.refused ||
        !reachable ||
        usableMobileManagementClient(connection) != null ||
        !waiting && failure == null) {
      return MobileManagementUnavailable(scope: widget.scope);
    }
    final muted = Theme.of(context).textTheme.bodySmall
        ?.copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant);
    return ListView(
      padding: const EdgeInsets.all(AleraTokens.spaceLg),
      children: [
        Row(
          spacing: AleraTokens.spaceSm,
          children: [
            const Icon(Icons.cloud_off_outlined),
            Expanded(
              child: ManagementText(
                waiting
                    ? 'Offline. These messages wait until the computer is reachable.'
                    : 'Offline. The chat shows again once the computer is reachable.',
              ),
            ),
          ],
        ),
        const SizedBox(height: AleraTokens.spaceMd),
        for (final message in messages)
          Card(
            key: ValueKey('management-offline-${message.id}'),
            child: Padding(
              padding: const EdgeInsets.all(AleraTokens.spaceMd),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text(managementSplitEditorContext(message.text).words),
                  if (message.attachments.isNotEmpty)
                    Text(
                      message.attachments.map((file) => file.name).join(', '),
                      style: muted,
                    ),
                  if (message.unconfirmed)
                    ManagementText(
                      'May already have reached the computer.',
                      style: muted,
                    )
                  else
                    OverflowBar(
                      alignment: MainAxisAlignment.end,
                      overflowAlignment: OverflowBarAlignment.end,
                      children: [
                        if (message.waiting)
                          TextButton(
                            onPressed: () => unawaited(_edit(message)),
                            child: const ManagementText('Edit'),
                          ),
                        TextButton(
                          onPressed: () => _remove(message),
                          child: const ManagementText('Cancel'),
                        ),
                      ],
                    ),
                ],
              ),
            ),
          ),
        for (final question in answers)
          Card(
            child: ListTile(
              title: const ManagementText(
                'An answer to a question waits to be sent.',
              ),
              trailing: TextButton(
                onPressed: () => _removeAnswer(question),
                child: const ManagementText('Cancel'),
              ),
            ),
          ),
        const SizedBox(height: AleraTokens.spaceMd),
        Center(
          child: OutlinedButton(
            onPressed: widget.scope.checking ? null : widget.scope.refresh,
            child: const ManagementText('Refresh'),
          ),
        ),
      ],
    );
  }
}

class _EditDialog extends StatefulWidget {
  const _EditDialog({required this.message});
  final ManagementRoomOutgoing message;

  @override
  State<_EditDialog> createState() => _EditDialogState();
}

class _EditDialogState extends State<_EditDialog> {
  late final _words = TextEditingController(text: widget.message.text);

  @override
  void dispose() {
    _words.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const ManagementText('Edit Message'),
    content: TextField(
      key: const ValueKey('management-offline-edit'),
      controller: _words,
      autofocus: true,
      minLines: 1,
      maxLines: 8,
      onChanged: (_) => setState(() {}),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const ManagementText('Close'),
      ),
      FilledButton(
        onPressed:
            _words.text.trim().isEmpty ||
                !managementWaitingTakes(widget.message, _words.text.trim())
            ? null
            : () => Navigator.of(context).pop(_words.text.trim()),
        child: const ManagementText('Save'),
      ),
    ],
  );
}
