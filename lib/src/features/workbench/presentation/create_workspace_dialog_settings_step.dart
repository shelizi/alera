part of 'create_workspace_dialog.dart';

class const _CreateWorkspaceSettingsStep({
  required final Project? project,
  required final String sourceBranch,
  required final bool reuseExistingBranch,
  required final TextEditingController newBranchController,
  required final String? newBranchError,
  required final String? branchValidationError,
  required final bool isValidatingBranch,
  required final ValueChanged<String> onNewBranchChanged,
  required final TextEditingController nameController,
  required final bool nameTouched,
  required final ValueChanged<String> onNameChanged,
  required final List<WorkspaceParentCandidate> parentCandidates,
  required final String? selectedParentWorkspaceId,
  required final ValueChanged<String?> onParentWorkspaceChanged,
  required final bool creating,
  required final VoidCallback onSubmit,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Column(
      mainAxisSize: .min,
      crossAxisAlignment: .start,
      children: <Widget>[
        if (!reuseExistingBranch)
          AleraTextField(
            controller: newBranchController,
            enabled: !creating,
            labelText: 'New Branch Name *',
            hintText: 'e.g. feature/terminal-tabs',
            errorText: newBranchError ?? branchValidationError,
            suffix: isValidatingBranch
                ? const SizedBox(
                    width: 12,
                    height: 12,
                    child: CircularProgressIndicator(strokeWidth: 1.5),
                  )
                : null,
            onChanged: onNewBranchChanged,
            onSubmitted: (_) => onSubmit(),
          ),
        ExpansionTile(
          tilePadding: EdgeInsets.zero,
          title: Text(context.tr('Advanced')),
          children: [
            _WorkspaceNameField(
              controller: nameController,
              enabled: !creating,
              showSync: !nameTouched && newBranchController.text.isNotEmpty,
              onChanged: onNameChanged,
              onSubmitted: onSubmit,
            ),
            const SizedBox(height: AleraTokens.space12),
            AleraDropdownField<String?>(
              value: selectedParentWorkspaceId,
              labelText: 'Parent Workspace',
              enabled: !creating,
              filterable: true,
              filterHintText: 'Search Workspaces',
              entries: [
                const AleraDropdownFieldEntry<String?>(
                  value: null,
                  label: 'No Parent',
                ),
                for (final candidate in parentCandidates)
                  AleraDropdownFieldEntry<String?>(
                    value: candidate.workspace.id,
                    label: _workspaceParentLabel(candidate),
                  ),
              ],
              onChanged: onParentWorkspaceChanged,
            ),
          ],
        ),
      ],
    );
  }
}

class const _WorkspaceNameField({
  required final TextEditingController controller,
  required final bool enabled,
  required final bool showSync,
  required final ValueChanged<String> onChanged,
  required final VoidCallback onSubmitted,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Row(
      crossAxisAlignment: .center,
      children: [
        Expanded(
          child: AleraTextField(
            controller: controller,
            enabled: enabled,
            labelText: 'Workspace Name (Optional)',
            onChanged: onChanged,
            onSubmitted: (_) => onSubmitted(),
          ),
        ),
        if (showSync) ...[
          const SizedBox(width: AleraTokens.space8),
          const Padding(
            padding: EdgeInsets.only(top: AleraTokens.space16),
            child: _WorkspaceNameSyncBadge(),
          ),
        ],
      ],
    );
  }
}

class const _WorkspaceNameSyncBadge() extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Container(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space6,
        vertical: AleraTokens.space2,
      ),
      decoration: BoxDecoration(
        color: AleraTokens.accentSubtle,
        borderRadius: BorderRadius.circular(AleraTokens.radiusSm),
        border: Border.all(color: AleraTokens.accent.withValues(alpha: 0.2)),
      ),
      child: Row(
        mainAxisSize: .min,
        children: [
          Icon(
            AleraIcons.link,
            size: 10,
            color: AleraTokens.accent.withValues(alpha: 0.7),
          ),
          const SizedBox(width: AleraTokens.space4),
          Text(
            context.tr('Sync'),
            style: theme.textTheme.labelSmall?.copyWith(
              color: AleraTokens.accent,
              fontWeight: .w500,
            ),
          ),
        ],
      ),
    );
  }
}

String _workspaceParentLabel(WorkspaceParentCandidate candidate) {
  final branch = candidate.workspace.branch;
  final suffix = branch == null || branch.isEmpty ? '' : ' - $branch';
  return '${candidate.project.name} / ${candidate.workspace.name}$suffix';
}
