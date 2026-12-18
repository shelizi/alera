part of 'create_workspace_screen.dart';

extension _CreateWorkspaceManualForm on _CreateWorkspaceScreenState {
  Widget _buildForm(BuildContext context) {
    return Column(
      children: [
        Expanded(
          child: ListView(
            padding: AleraTokens.pagePadding,
            children: <Widget>[
              AleraDropdownField<String>(
                value: _projectId,
                labelText: mobileText(context, 'Project'),
                hintText: mobileText(context, 'Select Project'),
                entries: <AleraDropdownFieldEntry<String>>[
                  for (final project in _orderedProjects)
                    AleraDropdownFieldEntry<String>(
                      value: project.id,
                      label: project.name,
                    ),
                ],
                enabled: !_creating,
                filterable: true,
                filterHintText: mobileText(context, 'Search Projects'),
                onChanged: _selectProject,
              ),
              const SizedBox(height: AleraTokens.spaceLg),
              SwitchListTile(
                contentPadding: EdgeInsets.zero,
                value: _reuseExistingBranch,
                onChanged: _creating || _loadingBranches
                    ? null
                    : (value) {
                        _update(() {
                          _reuseExistingBranch = value;
                          _sourceBranch = _preferredBranch(
                            value ? _availableExistingBranches : _branches,
                          );
                        });
                      },
                title: const MobileText('Reuse Existing Branch'),
              ),
              const SizedBox(height: AleraTokens.spaceSm),
              if (_loadingBranches)
                const Center(child: CircularProgressIndicator())
              else
                AleraDropdownField<String>(
                  value: _sourceBranch,
                  labelText: _reuseExistingBranch
                      ? mobileText(context, 'Existing Branch')
                      : mobileText(context, 'Source Branch'),
                  hintText: mobileText(context, 'Select Branch'),
                  entries: [
                    for (final branch
                        in _reuseExistingBranch
                            ? _availableExistingBranches
                            : _branches)
                      AleraDropdownFieldEntry<String>(
                        value: branch,
                        label: branch,
                      ),
                  ],
                  enabled: !_creating,
                  filterable: true,
                  filterHintText: mobileText(context, 'Search Branches'),
                  onChanged: (value) => _update(() => _sourceBranch = value),
                ),
              if (!_reuseExistingBranch) ...[
                const SizedBox(height: AleraTokens.spaceLg),
                TextField(
                  controller: _branch,
                  enabled: !_creating,
                  onChanged: (_) => _update(() {}),
                  decoration: InputDecoration(
                    labelText: mobileText(context, 'Branch Name'),
                  ),
                ),
              ],
              ExpansionTile(
                tilePadding: EdgeInsets.zero,
                title: const MobileText('Advanced'),
                children: [
                  TextField(
                    controller: _name,
                    enabled: !_creating,
                    decoration: InputDecoration(
                      labelText: mobileText(context, 'Display Name (Optional)'),
                    ),
                  ),
                  const SizedBox(height: AleraTokens.spaceLg),
                  AleraDropdownField<String?>(
                    value: _parentWorkspaceId,
                    labelText: mobileText(context, 'Parent Workspace'),
                    entries: [
                      AleraDropdownFieldEntry<String?>(
                        value: null,
                        label: mobileText(context, 'No Parent'),
                      ),
                      for (final workspace in _orderedParentWorkspaces)
                        AleraDropdownFieldEntry<String?>(
                          value: workspace.id,
                          label: _parentWorkspaceLabel(workspace),
                        ),
                    ],
                    enabled: !_creating,
                    filterable: true,
                    filterHintText: mobileText(context, 'Search Workspaces'),
                    onChanged: (value) =>
                        _update(() => _parentWorkspaceId = value),
                  ),
                ],
              ),
              if (_error != null) ...<Widget>[
                const SizedBox(height: AleraTokens.spaceMd),
                Text(
                  _branchLoadFailed
                      ? mobileText(
                          context,
                          'Could not load branches: {error}',
                          {'error': _error},
                        )
                      : mobileText(
                          context,
                          'Could not create workspace: {error}',
                          {'error': _error},
                        ),
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
              ],
            ],
          ),
        ),
        Padding(
          padding: AleraTokens.pagePadding,
          child: SizedBox(
            width: double.infinity,
            child: FilledButton.icon(
              onPressed: _canSubmit ? _create : null,
              icon: _creating
                  ? const SizedBox.square(
                      dimension: AleraTokens.spaceLg,
                      child: CircularProgressIndicator(
                        strokeWidth: AleraTokens.strokeSm,
                      ),
                    )
                  : const Icon(Icons.add),
              label: MobileText(_creating ? 'Creating' : 'Create Workspace'),
            ),
          ),
        ),
      ],
    );
  }
}
