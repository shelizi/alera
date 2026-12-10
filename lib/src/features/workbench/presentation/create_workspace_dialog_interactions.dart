part of 'create_workspace_dialog.dart';

extension _CreateWorkspaceDialogInteractions on _CreateWorkspaceDialogState {
  void _setProjectQuery(String value) {
    _update(() => _projectQuery = value);
  }

  void _setBranchQuery(String value) {
    _update(() => _branchQuery = value);
  }

  void _onManualSourceBranchChanged(String _) {
    _update(() {
      _sourceBranchError = null;
      if (_reuseExistingBranch) {
        final branch = _sourceBranchController.text.trim();
        _newBranchController.text = branch;
        if (!_nameTouched) {
          _nameController.text = branch;
        }
      }
    });
  }

  void _onNameChanged(String value) {
    _update(() {
      _nameTouched = value.isNotEmpty;
    });
  }

  void _setParentWorkspace(String? value) {
    _update(() => _selectedParentWorkspaceId = value);
  }

  void _submitFromButton() => _submit();

  void _retryBranches() {
    final project = _selectedProject;
    if (project != null) {
      _loadBranches(project);
    }
  }
}
