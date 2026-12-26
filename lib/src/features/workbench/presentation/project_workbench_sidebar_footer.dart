part of 'project_workbench_sidebar.dart';

class const _EmptyProjectsView({required final VoidCallback onAddProject})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return AleraEmptyState(
      icon: AleraIcons.folder,
      title: 'No projects yet',
      message: 'Add a git repository to create workspaces with terminal tabs.',
      action: FilledButton.icon(
        onPressed: onAddProject,
        icon: const Icon(AleraIcons.add, size: 16),
        label: Text(context.tr('Add Your First Project')),
      ),
    );
  }
}

class const _SidebarFooter({required final VoidCallback onAddProject})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return SizedBox(
      height: AleraTokens.sidebarHeaderHeight,
      child: DecoratedBox(
        decoration: const BoxDecoration(color: AleraTokens.surface),
        child: Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: AleraTokens.space8,
            vertical: AleraTokens.space4,
          ),
          child: Align(
            alignment: Alignment.centerLeft,
            child: OutlinedButton.icon(
              onPressed: onAddProject,
              icon: const Icon(AleraIcons.newFolder),
              label: Text(
                context.tr('Add Project'),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
          ),
        ),
      ),
    );
  }
}
