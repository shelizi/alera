import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';

/// How the commands of one piece of external work are read and stopped.
typedef ManagementCommandSource = ({
  int count,
  int running,
  Future<List<ManagementExternalCommand>> Function() load,
  Future<void> Function(String commandId) stop,
});

const _stateNames = {
  'running': 'Running',
  'exited': 'Finished',
  'stopped': 'Stopped',
  'timedOut': 'Ran Out of Time',
  'accessEnded': 'Stopped Because Access Ended',
  'lost': 'Ended When Alera Restarted',
};

/// The commands an external Agent ran for this work, closed until opened.
class ManagementExternalCommands extends StatefulWidget {
  const ManagementExternalCommands(this.source, {super.key});

  final ManagementCommandSource source;

  @override
  State<ManagementExternalCommands> createState() =>
      _ManagementExternalCommandsState();
}

class _ManagementExternalCommandsState
    extends State<ManagementExternalCommands> {
  bool _open = false;
  bool _failed = false;
  List<ManagementExternalCommand> _items = const [];

  @override
  void didUpdateWidget(ManagementExternalCommands oldWidget) {
    super.didUpdateWidget(oldWidget);
    final changed =
        oldWidget.source.count != widget.source.count ||
        oldWidget.source.running != widget.source.running;
    if (_open && changed) _load();
  }

  Future<void> _load() async {
    var failed = false;
    var items = _items;
    try {
      items = await widget.source.load();
    } catch (_) {
      failed = true;
    }
    if (!mounted) return;
    setState(() {
      _items = items;
      _failed = failed;
    });
  }

  Future<void> _stop(String id) async {
    try {
      await widget.source.stop(id);
    } catch (_) {
      // The list below still shows it running.
    }
    await _load();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final running = widget.source.running;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        TextButton.icon(
          key: const ValueKey('management-external-commands'),
          icon: Icon(_open ? Icons.expand_less : Icons.expand_more, size: 16),
          label: Text(
            [
              managementText(context, 'Commands: {count}', {
                'count': widget.source.count,
              }),
              if (running > 0)
                managementText(context, '{count} running', {'count': running}),
            ].join(' · '),
          ),
          onPressed: () {
            setState(() => _open = !_open);
            if (_open) _load();
          },
        ),
        if (_open && _failed)
          Text(
            managementText(context, 'Could not read the commands.'),
            style: muted?.copyWith(color: theme.colorScheme.error),
          ),
        if (_open)
          for (final item in _items)
            Padding(
              padding: const EdgeInsets.only(bottom: 6),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        SelectableText(
                          item.command,
                          style: theme.textTheme.bodySmall?.copyWith(
                            fontFamily: 'JetBrains Mono',
                          ),
                        ),
                        Text(
                          [
                            managementText(
                              context,
                              _stateNames[item.state] ?? 'State Unknown',
                            ),
                            if (item.exitCode case final code?)
                              managementText(context, 'Exit code {code}', {
                                'code': code,
                              }),
                            managementText(context, 'Folder: {folder}', {
                              'folder': item.folder,
                            }),
                            if (item.startedAt?.toLocal() case final at?)
                              MaterialLocalizations.of(context)
                                  .formatTimeOfDay(TimeOfDay.fromDateTime(at)),
                          ].join(' · '),
                          style: muted,
                        ),
                      ],
                    ),
                  ),
                  if (item.state == 'running')
                    TextButton(
                      key: ValueKey('management-command-stop-${item.id}'),
                      style: TextButton.styleFrom(
                        foregroundColor: ManagementColors.waiting,
                      ),
                      onPressed: () => _stop(item.id),
                      child: Text(managementText(context, 'Stop')),
                    ),
                ],
              ),
            ),
      ],
    );
  }
}
