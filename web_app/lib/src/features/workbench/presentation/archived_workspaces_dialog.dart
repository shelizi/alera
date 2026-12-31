import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/date_text.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The archived workspaces of a Host. Ends with the one to restore.
class const ArchivedWorkspacesDialog({
  super.key,
  required final HostCatalog catalog,
}) extends StatefulWidget {
  @override
  State<ArchivedWorkspacesDialog> createState() =>
      _ArchivedWorkspacesDialogState();
}

class _ArchivedWorkspacesDialogState extends State<ArchivedWorkspacesDialog> {
  static const _width = 480.0;
  static const _height = 360.0;

  /// The one archived last comes first.
  late final _all = [...widget.catalog.archived]
    ..sort((a, b) => b.archivedAt!.compareTo(a.archivedAt!));
  late final _projects = {
    for (final project in widget.catalog.projects) project.id: project.name,
  };
  String _query = '';

  bool _matches(WorkspaceSummary workspace) => [
    workspace.name,
    ?workspace.branch,
    ?_projects[workspace.projectId],
  ].any((text) => text.toLowerCase().contains(_query));

  @override
  Widget build(BuildContext context) {
    final shown = _all.where(_matches).toList();
    return AlertDialog(
      title: const Tr('Archived Workspaces'),
      content: SizedBox(
        width: _width,
        height: _height,
        child: _all.isEmpty
            ? AleraEmptyState(message: context.tr('No archived workspaces'))
            : Column(
                children: [
                  TextField(
                    onChanged: (text) =>
                        setState(() => _query = text.trim().toLowerCase()),
                    decoration: InputDecoration(
                      hintText: context.tr('Search workspaces'),
                    ),
                  ),
                  const SizedBox(height: AleraTokens.space8),
                  Expanded(
                    child: shown.isEmpty
                        ? AleraEmptyState(
                            message: context.tr('Nothing matches.'),
                          )
                        : ListView.builder(
                            itemCount: shown.length,
                            itemBuilder: (_, index) =>
                                _row(context, shown[index]),
                          ),
                  ),
                ],
              ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Tr('Close'),
        ),
      ],
    );
  }

  Widget _row(BuildContext context, WorkspaceSummary workspace) => ListTile(
    key: ValueKey(workspace.id),
    dense: true,
    contentPadding: EdgeInsets.zero,
    leading: const Icon(LucideIcons.archive, size: AleraTokens.space16),
    title: Text(workspace.name),
    subtitle: Text(
      [
        ?_projects[workspace.projectId],
        ?workspace.branch,
        dateTimeText(context, workspace.archivedAt!.toLocal()),
      ].join(' · '),
    ),
    trailing: TextButton(
      onPressed: () => Navigator.of(context).pop(workspace),
      child: const Tr('Restore'),
    ),
  );
}
