part of 'create_workspace_dialog.dart';

class const _ProjectPicker({
  required final List<Project> projects,
  required final Project? selectedProject,
  required final String query,
  required final TextEditingController controller,
  required final ValueChanged<String> onQueryChanged,
  required final ValueChanged<Project> onSelectProject,
  required final String? Function(Project project) getProjectActiveBranch,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return AleraDropdownField<String>(
      value: selectedProject?.id,
      labelText: 'Project',
      filterable: true,
      filterHintText: 'Search projects',
      entries: [
        for (final project in projects)
          AleraDropdownFieldEntry<String>(
            value: project.id,
            label: project.name,
          ),
      ],
      onChanged: (id) {
        for (final project in projects) {
          if (project.id == id) {
            onSelectProject(project);
            return;
          }
        }
      },
    );
  }
}

class const _SourceBranchPicker({
  required final String label,
  required final String searchHint,
  required final String emptyMessage,
  required final List<String> branches,
  required final String? selectedBranch,
  required final String query,
  required final TextEditingController controller,
  required final ValueChanged<String> onQueryChanged,
  required final ValueChanged<String> onSelectBranch,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return AleraDropdownField<String>(
      value: selectedBranch,
      labelText: label,
      filterable: true,
      filterHintText: searchHint,
      entries: [
        for (final branch in branches)
          AleraDropdownFieldEntry<String>(value: branch, label: branch),
      ],
      onChanged: onSelectBranch,
    );
  }
}

class const _LoadingBranches() extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return AleraPanel(
      borderRadius: AleraTokens.radiusMd,
      children: <Widget>[
        Container(
          height: 72,
          alignment: Alignment.center,
          child: Row(
            mainAxisSize: .min,
            children: <Widget>[
              const SizedBox(
                width: 14,
                height: 14,
                child: CircularProgressIndicator(strokeWidth: 2),
              ),
              const SizedBox(width: AleraTokens.space8),
              Text(
                context.tr('Loading source branches'),
                style: theme.textTheme.bodySmall?.copyWith(
                  color: AleraTokens.foregroundMuted,
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}
