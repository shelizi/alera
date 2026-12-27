import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/workspace_branches.dart';
import 'package:alera_web/src/features/workbench/presentation/refresh_idle.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Creates a worktree on the Host. Pops the result once it exists.
class const CreateWorkspaceDialog({
  super.key,
  required final String runtimeId,
  required final MobileRuntimeClient client,
  required final ProjectSummary project,

  /// Branches that already have a workspace, which cannot be checked out twice.
  required final Set<String> usedBranches,

  /// Any workspace of [project].
  final String? workspaceId,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<CreateWorkspaceDialog> createState() =>
      _CreateWorkspaceDialogState();
}

class _CreateWorkspaceDialogState extends ConsumerState<CreateWorkspaceDialog> {
  static const _width = 420.0;
  static const _menuHeight = 320.0;

  final _branch = TextEditingController();
  late final _branches = projectBranchesProvider(
    widget.runtimeId,
    widget.project.id,
    workspaceId: widget.workspaceId,
  );
  bool _existing = false;
  String? _selected;
  bool _creating = false;
  Object? _error;

  @override
  void initState() {
    super.initState();
    // What was read before is shown until the Host has answered.
    if (widget.workspaceId case final workspaceId?) {
      refreshIdle(ref, branchNamesProvider(widget.runtimeId, workspaceId));
    }
    refreshIdle(ref, _branches);
  }

  @override
  void dispose() {
    _branch.dispose();
    super.dispose();
  }

  List<String> _options(ProjectBranches branches) => _existing
      ? [
          for (final branch in branches.localBranches)
            if (!widget.usedBranches.contains(branch)) branch,
        ]
      : branches.branches;

  String? _preferred(List<String> options) => options.contains(_selected)
      ? _selected
      : ['main', 'master'].where(options.contains).firstOrNull ??
            options.firstOrNull;

  Future<void> _create(String source) async {
    setState(() {
      _creating = true;
      _error = null;
    });
    try {
      final created = await widget.client.createManagedWorkspace(
        projectId: widget.project.id,
        branch: _existing ? source : _branch.text.trim(),
        sourceBranch: _existing ? null : source,
        reuseExistingBranch: _existing,
      );
      // The worktree exists from here on, whether or not its setup starts.
      final result = await launchDeferredWorkspaceSetup(widget.client, created);
      if (mounted) Navigator.of(context).pop(result);
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _creating = false;
          _error = error;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final read = ref.watch(_branches);
    final branches = read.value;
    final options = branches == null ? const <String>[] : _options(branches);
    final source = _preferred(options);
    final ready =
        !_creating &&
        source != null &&
        (_existing || _branch.text.trim().isNotEmpty);
    final error = _error ?? read.error;
    return AlertDialog(
      title: Text(
        context.tr('New Workspace in {project}', {
          'project': widget.project.name,
        }),
      ),
      content: SizedBox(
        width: _width,
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .stretch,
          spacing: AleraTokens.space12,
          children: [
            SegmentedButton<bool>(
              segments: const [
                ButtonSegment(value: false, label: Tr('New Branch')),
                ButtonSegment(value: true, label: Tr('Existing Branch')),
              ],
              selected: {_existing},
              onSelectionChanged: _creating
                  ? null
                  : (value) => setState(() => _existing = value.single),
            ),
            if (!_existing)
              TextField(
                controller: _branch,
                autofocus: true,
                enabled: !_creating,
                decoration: InputDecoration(
                  labelText: context.tr('Branch Name'),
                ),
                onChanged: (_) => setState(() {}),
                onSubmitted: (_) {
                  if (ready) unawaited(_create(source));
                },
              ),
            if (branches == null && error == null)
              const LinearProgressIndicator()
            else if (branches != null && options.isEmpty)
              const Tr('Every local branch already has a workspace.')
            else if (branches != null)
              DropdownMenu(
                key: ValueKey(_existing),
                label: Text(
                  _existing ? context.tr('Branch') : context.tr('Start From'),
                ),
                enabled: !_creating,
                enableFilter: true,
                requestFocusOnTap: true,
                expandedInsets: .zero,
                menuHeight: _menuHeight,
                initialSelection: source,
                onSelected: (branch) => setState(() => _selected = branch),
                dropdownMenuEntries: [
                  for (final branch in options)
                    DropdownMenuEntry(value: branch, label: branch),
                ],
              ),
            if (error != null)
              SelectableText(
                context.tr(errorText(error)),
                style: const TextStyle(color: AleraTokens.error),
              ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: _creating ? null : () => Navigator.of(context).pop(),
          child: const Tr('Cancel'),
        ),
        FilledButton(
          onPressed: ready ? () => unawaited(_create(source)) : null,
          child: Text(
            _creating ? context.tr('Creating...') : context.tr('Create'),
          ),
        ),
      ],
    );
  }
}
