import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/date_text.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:flutter/material.dart';

/// Archived workspaces of a Host, newest first. Returns the restored one.
class const ArchivedWorkspacesDialog({
  super.key,
  required final MobileRuntimeClient client,
  required final List<ProjectSummary> projects,
  required final List<WorkspaceSummary> workspaces,
}) extends StatefulWidget {
  @override
  State<ArchivedWorkspacesDialog> createState() =>
      _ArchivedWorkspacesDialogState();
}

class _ArchivedWorkspacesDialogState extends State<ArchivedWorkspacesDialog> {
  static const _width = 480.0;
  static const _height = 360.0;

  late final _projects = {
    for (final project in widget.projects) project.id: project.name,
  };
  late final _workspaces = [...widget.workspaces]
    ..sort((a, b) => b.archivedAt!.compareTo(a.archivedAt!));
  bool _busy = false;

  Future<void> _restore(WorkspaceSummary workspace) async {
    setState(() => _busy = true);
    try {
      final restored = await widget.client.restoreWorkspace(workspace.id);
      if (mounted) Navigator.of(context).pop(restored);
    } on Object catch (error) {
      if (!mounted) return;
      showError(context, error);
      setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text('Archived Workspaces'),
    content: SizedBox(
      width: _width,
      height: _height,
      child: ListView.builder(
        itemCount: _workspaces.length,
        itemBuilder: (context, index) {
          final workspace = _workspaces[index];
          return ListTile(
            key: ValueKey(workspace.id),
            dense: true,
            contentPadding: EdgeInsets.zero,
            title: Text(workspace.name, overflow: .ellipsis),
            subtitle: Text(
              [
                ?_projects[workspace.projectId],
                ?workspace.branch,
                dateTimeText(context, workspace.archivedAt!.toLocal()),
              ].join(' - '),
              overflow: .ellipsis,
            ),
            trailing: TextButton(
              onPressed: _busy ? null : () => _restore(workspace),
              child: const Text('Restore'),
            ),
          );
        },
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Text('Close'),
      ),
    ],
  );
}
