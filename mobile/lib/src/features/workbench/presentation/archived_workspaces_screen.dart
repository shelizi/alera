import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Archived items are still registered Workspaces, not deleted Git worktrees.
class const ArchivedWorkspacesScreen({super.key, required final String hostId})
    extends ConsumerStatefulWidget {
  @override
  ConsumerState<ArchivedWorkspacesScreen> createState() =>
      _ArchivedWorkspacesScreenState();
}

class _ArchivedWorkspacesScreenState
    extends ConsumerState<ArchivedWorkspacesScreen> {
  String _query = '';
  String? _pendingId;

  Future<void> _restore(
    WorkspaceSummary workspace, {
    required bool open,
  }) async {
    if (_pendingId != null) return;
    setState(() => _pendingId = workspace.id);
    try {
      final restored = await ref
          .read(workspaceListControllerProvider(widget.hostId).notifier)
          .restoreWorkspace(workspace);
      if (!mounted) return;
      if (open) {
        await Navigator.of(context).push(
          MaterialPageRoute<void>(
            builder: (_) =>
                WorkspaceTabsScreen(hostId: widget.hostId, workspace: restored),
          ),
        );
      } else {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: MobileText('Workspace restored')),
        );
      }
    } on Object {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText(
              'Restore not confirmed. Refresh the workspace list and retry.',
            ),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _pendingId = null);
    }
  }

  Future<void> _refresh() async {
    ref.invalidate(workspaceListControllerProvider(widget.hostId));
    try {
      await ref.read(workspaceListControllerProvider(widget.hostId).future);
    } on Object {
      // The watched provider renders the connection error.
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = ref.watch(workspaceListControllerProvider(widget.hostId));
    final data = state.value;
    final projects = {
      for (final project in data?.projects ?? []) project.id: project.name,
    };
    final sections = {
      for (final section in data?.sections ?? []) section.id: section.name,
    };
    final all = (data?.workspaces ?? [])
        .where(
          (workspace) => workspace.status == 'active' && workspace.isArchived,
        )
        .toList();
    final terms = _query
        .trim()
        .toLowerCase()
        .split(RegExp(r'\s+'))
        .where((term) => term.isNotEmpty)
        .toList();
    final matches =
        all.where((workspace) {
          final text = [
            workspace.name,
            workspace.branch ?? '',
            workspace.path,
            projects[workspace.projectId] ?? workspace.projectId,
            sections[workspace.sectionId] ?? '',
            ...workspace.tagNames,
          ].join(' ').toLowerCase();
          return terms.every(text.contains);
        }).toList()..sort((left, right) {
          final date = right.archivedAt!.compareTo(left.archivedAt!);
          return date != 0 ? date : left.id.compareTo(right.id);
        });
    final canRestore =
        data?.supportsWorkspaceArchive == true &&
        data?.supportsMutations == true;
    return Scaffold(
      appBar: AppBar(
        title: const MobileText('Archived Workspaces'),
        actions: [
          IconButton(
            tooltip: mobileText(context, 'Refresh archive'),
            onPressed: _pendingId == null ? _refresh : null,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: Column(
          children: [
            Padding(
              padding: AleraTokens.contentPadding,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  AleraSearchField(
                    hintText: mobileText(context, 'Search archived workspaces'),
                    dense: true,
                    onChanged: (value) => setState(() => _query = value),
                  ),
                  const SizedBox(height: AleraTokens.space8),
                  Text(
                    mobileText(
                      context,
                      '{count} of {total} archived workspaces',
                      {'count': matches.length, 'total': all.length},
                    ),
                  ),
                  if (data != null && !canRestore)
                    const MobileText(
                      'Update the Host to restore workspaces from mobile.',
                    ),
                ],
              ),
            ),
            if (state.isLoading || _pendingId != null)
              const LinearProgressIndicator(),
            Expanded(
              child: state.hasError && data == null
                  ? Center(
                      child: TextButton(
                        onPressed: _refresh,
                        child: const MobileText(
                          'Could not load archive. Retry',
                        ),
                      ),
                    )
                  : RefreshIndicator(
                      onRefresh: _refresh,
                      child: ListView.builder(
                        physics: const AlwaysScrollableScrollPhysics(),
                        itemCount: matches.isEmpty ? 1 : matches.length,
                        itemBuilder: (context, index) {
                          if (matches.isEmpty) {
                            return Padding(
                              padding: AleraTokens.contentPadding,
                              child: MobileText(
                                all.isEmpty
                                    ? 'No archived workspaces'
                                    : 'No matching workspaces',
                              ),
                            );
                          }
                          final workspace = matches[index];
                          final subtitle = [
                            projects[workspace.projectId] ??
                                workspace.projectId,
                            if (workspace.branch != null) workspace.branch!,
                            if (sections[workspace.sectionId] != null)
                              sections[workspace.sectionId]!,
                            ...workspace.tagNames,
                            workspace.archivedAt!
                                .toLocal()
                                .toString()
                                .split('.')
                                .first,
                          ].join(' · ');
                          return ListTile(
                            key: ValueKey(workspace.id),
                            leading: const Icon(Icons.archive_outlined),
                            title: Text(
                              workspace.name,
                              maxLines: 2,
                              overflow: TextOverflow.ellipsis,
                            ),
                            subtitle: Text(
                              subtitle,
                              maxLines: 3,
                              overflow: TextOverflow.ellipsis,
                            ),
                            onTap: canRestore && _pendingId == null
                                ? () => _restore(workspace, open: true)
                                : null,
                            trailing: TextButton(
                              onPressed: canRestore && _pendingId == null
                                  ? () => _restore(workspace, open: false)
                                  : null,
                              child: const MobileText('Restore'),
                            ),
                          );
                        },
                      ),
                    ),
            ),
          ],
        ),
      ),
    );
  }
}
