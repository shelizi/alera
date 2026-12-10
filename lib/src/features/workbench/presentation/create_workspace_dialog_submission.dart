part of 'create_workspace_dialog.dart';

extension _CreateWorkspaceDialogSubmission on _CreateWorkspaceDialogState {
  void _submit() async {
    final project = _selectedProject;
    if (_creating ||
        _loadingBranches ||
        _isValidatingBranch ||
        (_reuseExistingBranch && _loadingLocalBranches) ||
        project == null) {
      return;
    }
    final sourceBranch = (_selectedSourceBranch ?? _sourceBranchController.text)
        .trim();
    final newBranchName = _targetBranchName(sourceBranch);
    final name = _nameController.text.trim();

    final sourceBranchError = sourceBranch.isEmpty
        ? _sourceBranchRequiredError()
        : null;
    final newBranchError = newBranchName.isEmpty
        ? _targetBranchRequiredError()
        : null;

    if (sourceBranchError != null || newBranchError != null) {
      _update(() {
        _sourceBranchError = sourceBranchError;
        _newBranchError = newBranchError;
      });
      return;
    }

    if (_branchValidationError != null) {
      return;
    }

    _update(() {
      _creating = true;
      _creationError = null;
    });

    try {
      final result = await widget.onCreateWorkspace(
        project: project,
        sourceBranch: sourceBranch,
        newBranchName: newBranchName,
        reuseExistingBranch: _reuseExistingBranch,
        name: name.isEmpty ? null : name,
        parentWorkspaceId: _selectedParentWorkspaceId,
      );
      if (!mounted) {
        return;
      }
      Navigator.of(context).pop(result);
    } catch (error) {
      if (mounted) {
        _update(() {
          _creating = false;
          _creationError = error.toString();
        });
      }
    }
  }
}
