import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/forms/alera_checkbox.dart';
import 'package:alera/src/design_system/forms/alera_text_field.dart';
import 'package:alera/src/design_system/layout/alera_dialog.dart';
import 'package:flutter/material.dart';

class const BranchCreateLocalInput({
  required final String name,
  required final bool switchAfterCreate,
});

Future<BranchCreateLocalInput?> showWorkspaceBranchCreateDialog(
  BuildContext context, {
  required String currentBranch,
  required Set<String> existingBranches,
  required Future<bool> Function(String name) validateBranchName,
  bool hasPendingChanges = false,
  bool Function()? hasUnsavedEditorChanges,
  Listenable? unsavedChangesListenable,
}) {
  return showDialog<BranchCreateLocalInput>(
    context: context,
    builder: (_) => _WorkspaceBranchCreateDialog(
      currentBranch: currentBranch,
      existingBranches: existingBranches,
      validateBranchName: validateBranchName,
      hasPendingChanges: hasPendingChanges,
      hasUnsavedEditorChanges: hasUnsavedEditorChanges,
      unsavedChangesListenable: unsavedChangesListenable,
    ),
  );
}

class const _WorkspaceBranchCreateDialog({
  required final String currentBranch,
  required final Set<String> existingBranches,
  required final Future<bool> Function(String name) validateBranchName,
  required final bool hasPendingChanges,
  final bool Function()? hasUnsavedEditorChanges,
  final Listenable? unsavedChangesListenable,
}) extends StatefulWidget {
  @override
  State<_WorkspaceBranchCreateDialog> createState() =>
      _WorkspaceBranchCreateDialogState();
}

class _WorkspaceBranchCreateDialogState
    extends State<_WorkspaceBranchCreateDialog> {
  final TextEditingController _controller = TextEditingController();
  bool _switchAfterCreate = true;
  bool _validating = false;
  bool _nameValid = false;
  bool _submitting = false;
  int _validationGeneration = 0;
  String? _errorText;

  @override
  void initState() {
    super.initState();
    widget.unsavedChangesListenable?.addListener(_onUnsavedChangesUpdated);
  }

  @override
  void didUpdateWidget(covariant _WorkspaceBranchCreateDialog oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(
      oldWidget.unsavedChangesListenable,
      widget.unsavedChangesListenable,
    )) {
      oldWidget.unsavedChangesListenable?.removeListener(
        _onUnsavedChangesUpdated,
      );
      widget.unsavedChangesListenable?.addListener(_onUnsavedChangesUpdated);
    }
  }

  void _onUnsavedChangesUpdated() {
    if (mounted) {
      setState(() {});
    }
  }

  @override
  void dispose() {
    widget.unsavedChangesListenable?.removeListener(_onUnsavedChangesUpdated);
    _validationGeneration += 1;
    _controller.dispose();
    super.dispose();
  }

  void _onNameChanged(String raw) {
    final name = raw.trim();
    final generation = ++_validationGeneration;
    if (name.isEmpty) {
      setState(() {
        _validating = false;
        _nameValid = false;
        _errorText = null;
      });
      return;
    }
    if (widget.existingBranches.contains(name)) {
      setState(() {
        _validating = false;
        _nameValid = false;
        _errorText = 'Name already exists. Choose a different name.';
      });
      return;
    }
    setState(() {
      _validating = true;
      _nameValid = false;
      _errorText = null;
    });
    unawaited(_validateAsync(name, generation));
  }

  Future<void> _validateAsync(String name, int generation) async {
    final bool valid;
    try {
      valid = await widget.validateBranchName(name);
    } on Object {
      if (!mounted || generation != _validationGeneration) return;
      setState(() {
        _validating = false;
        _nameValid = false;
        _errorText = 'Enter a valid local branch name.';
      });
      return;
    }
    if (!mounted || generation != _validationGeneration) return;
    setState(() {
      _validating = false;
      _nameValid = valid;
      _errorText = valid ? null : 'Enter a valid local branch name.';
    });
  }

  Future<void> _submit() async {
    if (_submitting) return;
    final name = _controller.text.trim();
    if (name.isEmpty) {
      setState(() => _errorText = 'Branch name is required.');
      return;
    }
    if (widget.existingBranches.contains(name)) {
      setState(() {
        _nameValid = false;
        _errorText = 'Name already exists. Choose a different name.';
      });
      return;
    }
    final blockedByUnsaved =
        _switchAfterCreate && (widget.hasUnsavedEditorChanges?.call() ?? false);
    if (blockedByUnsaved || (_switchAfterCreate && widget.hasPendingChanges)) {
      setState(() {});
      return;
    }
    if (!_nameValid) {
      final generation = ++_validationGeneration;
      setState(() {
        _submitting = true;
        _validating = true;
      });
      bool valid;
      try {
        valid = await widget.validateBranchName(name);
      } on Object {
        valid = false;
      }
      if (!mounted || generation != _validationGeneration) return;
      setState(() {
        _submitting = false;
        _validating = false;
        _nameValid = valid;
        _errorText = valid ? null : 'Enter a valid local branch name.';
      });
      if (!valid) return;
    }
    if (!mounted) return;
    if (_switchAfterCreate &&
        (widget.hasUnsavedEditorChanges?.call() ?? false)) {
      setState(() {});
      return;
    }
    Navigator.of(context).pop(
      BranchCreateLocalInput(name: name, switchAfterCreate: _switchAfterCreate),
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final blockedByUnsaved =
        _switchAfterCreate && (widget.hasUnsavedEditorChanges?.call() ?? false);
    final blockedByDirty = _switchAfterCreate && widget.hasPendingChanges;
    final canSubmit =
        !_submitting &&
        !_validating &&
        _nameValid &&
        _errorText == null &&
        !blockedByUnsaved &&
        !blockedByDirty;
    final helperText = blockedByUnsaved
        ? 'Save unsaved editor buffers before changing Git'
        : blockedByDirty
        ? 'Save, commit, or stash working tree changes before switching, or clear "Switch After Creating".'
        : 'The new branch starts at the current commit.';

    return AleraDialog(
      maxWidth: 460,
      child: Padding(
        padding: const EdgeInsets.all(AleraTokens.space20),
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .start,
          children: <Widget>[
            Text(
              context.tr('Create Local Branch'),
              style: theme.textTheme.titleMedium,
            ),
            const SizedBox(height: AleraTokens.space8),
            Text(
              '${context.tr('Current Branch')}: ${widget.currentBranch}',
              style: theme.textTheme.bodySmall?.copyWith(
                color: AleraTokens.foregroundMuted,
              ),
            ),
            const SizedBox(height: AleraTokens.space16),
            AleraTextField(
              key: const ValueKey<String>('workspace-branch-create-name'),
              controller: _controller,
              autofocus: true,
              labelText: 'New Branch Name',
              errorText: _errorText,
              onChanged: _onNameChanged,
              onSubmitted: (_) => unawaited(_submit()),
            ),
            const SizedBox(height: AleraTokens.space12),
            AleraCheckbox(
              key: const ValueKey<String>('workspace-branch-create-switch'),
              value: _switchAfterCreate,
              label: 'Switch After Creating',
              onChanged: (value) => setState(() => _switchAfterCreate = value),
            ),
            const SizedBox(height: AleraTokens.space8),
            Text(
              context.tr(helperText),
              style: theme.textTheme.bodySmall?.copyWith(
                color: (blockedByUnsaved || blockedByDirty)
                    ? AleraTokens.warning
                    : AleraTokens.foregroundMuted,
              ),
            ),
            const SizedBox(height: AleraTokens.space20),
            Align(
              alignment: Alignment.centerRight,
              child: Wrap(
                alignment: WrapAlignment.end,
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: AleraTokens.space8,
                runSpacing: AleraTokens.space8,
                children: <Widget>[
                  TextButton(
                    onPressed: () => Navigator.of(context).pop(),
                    child: Text(context.tr('Cancel')),
                  ),
                  FilledButton(
                    key: const ValueKey<String>(
                      'workspace-branch-create-submit',
                    ),
                    onPressed: canSubmit ? () => unawaited(_submit()) : null,
                    child: Text(context.tr('Create Local Branch')),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
