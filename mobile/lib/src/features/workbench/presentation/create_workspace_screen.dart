import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_selection_order.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_creation_result.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/domain/workspace_parent_selection_order.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

part 'create_workspace_manual.dart';

class const CreateWorkspaceScreen({
  super.key,
  required final String hostId,
  required final List<ProjectSummary> projects,
  required final List<WorkspaceSummary> workspaces,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<CreateWorkspaceScreen> createState() =>
      _CreateWorkspaceScreenState();
}

class _CreateWorkspaceScreenState extends ConsumerState<CreateWorkspaceScreen> {
  final TextEditingController _branch = TextEditingController();
  final TextEditingController _name = TextEditingController();
  String? _projectId;
  List<String> _branches = const <String>[];
  String? _sourceBranch;
  String? _parentWorkspaceId;
  bool _reuseExistingBranch = false;
  bool _loadingBranches = false;
  bool _creating = false;
  String? _error;
  bool _branchLoadFailed = false;

  List<ProjectSummary> get _orderedProjects => sortProjectsForSelection(
    widget.projects.where((project) => project.supportsLinkedWorkspaces),
  );

  List<String> get _availableExistingBranches => _branches
      .where(
        (branch) =>
            !branch.startsWith('origin/') &&
            !widget.workspaces.any(
              (workspace) =>
                  workspace.projectId == _projectId &&
                  workspace.status == 'active' &&
                  workspace.branch == branch,
            ),
      )
      .toList();

  List<WorkspaceSummary> get _orderedParentWorkspaces =>
      _parentWorkspacesFor(_projectId);

  List<WorkspaceSummary> _parentWorkspacesFor(String? preferredProjectId) {
    final projectNameById = <String, String>{
      for (final project in widget.projects) project.id: project.name,
    };
    return <WorkspaceSummary>[...widget.workspaces]
        .where((workspace) => workspace.status == 'active')
        .toList(growable: false)
      ..sort(
        (left, right) => compareWorkspaceParentSelectionKeys(
          (
            isDefault: left.isMain,
            projectId: left.projectId,
            projectName: projectNameById[left.projectId] ?? left.projectId,
            workspaceId: left.id,
            workspaceName: left.name,
          ),
          (
            isDefault: right.isMain,
            projectId: right.projectId,
            projectName: projectNameById[right.projectId] ?? right.projectId,
            workspaceId: right.id,
            workspaceName: right.name,
          ),
          preferredProjectId: preferredProjectId,
        ),
      );
  }

  String _parentWorkspaceLabel(WorkspaceSummary workspace) {
    String? projectName;
    for (final project in widget.projects) {
      if (project.id == workspace.projectId) {
        projectName = project.name;
        break;
      }
    }
    final branch = workspace.branch?.trim();
    final suffix = branch == null || branch.isEmpty ? '' : ' - $branch';
    return '${projectName ?? workspace.projectId} / ${workspace.name}$suffix';
  }

  @override
  void initState() {
    super.initState();
    final project = _orderedProjects.firstOrNull;
    if (project != null) {
      _selectProject(project.id);
    }
  }

  @override
  void dispose() {
    _branch.dispose();
    _name.dispose();
    super.dispose();
  }

  void _update(VoidCallback update) => setState(update);

  Future<void> _selectProject(String projectId) async {
    setState(() {
      _projectId = projectId;
      _branches = const <String>[];
      _sourceBranch = null;
      _parentWorkspaceId = null;
      _loadingBranches = true;
      _error = null;
      _branchLoadFailed = false;
    });
    try {
      final client = await ref.read(
        workspaceClientProvider(widget.hostId).future,
      );
      final branches = await client.listBranches(projectId);
      if (!mounted || _projectId != projectId) {
        return;
      }
      setState(() {
        _branches = branches.branches;
        _sourceBranch = _preferredBranch(
          _reuseExistingBranch ? _availableExistingBranches : _branches,
        );
      });
    } on Object catch (error) {
      if (mounted && _projectId == projectId) {
        setState(() {
          _error = error.toString();
          _branchLoadFailed = true;
        });
      }
    } finally {
      if (mounted && _projectId == projectId) {
        setState(() {
          _loadingBranches = false;
        });
      }
    }
  }

  bool get _canSubmit {
    if (_creating ||
        _loadingBranches ||
        _projectId == null ||
        (_reuseExistingBranch
            ? _sourceBranch == null
            : _branch.text.trim().isEmpty)) {
      return false;
    }
    return _reuseExistingBranch || _sourceBranch != null;
  }

  Future<void> _create() async {
    if (!_canSubmit) return;
    setState(() {
      _creating = true;
      _error = null;
      _branchLoadFailed = false;
    });
    try {
      final name = _name.text.trim();
      final result = await ref
          .read(workspaceListControllerProvider(widget.hostId).notifier)
          .createWorkspace(
            projectId: _projectId!,
            branch: _reuseExistingBranch ? _sourceBranch! : _branch.text.trim(),
            sourceBranch: _reuseExistingBranch ? null : _sourceBranch,
            reuseExistingBranch: _reuseExistingBranch,
            name: name.isEmpty ? null : name,
            parentWorkspaceId: _parentWorkspaceId,
          );
      if (mounted) {
        _showCreationMessage(result);
        _openWorkspace(result);
      }
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _error = error.toString();
        });
      }
    } finally {
      if (mounted) {
        setState(() {
          _creating = false;
        });
      }
    }
  }

  String? _preferredBranch(List<String> branches) {
    for (final candidate in [
      'main',
      'origin/main',
      'master',
      'origin/master',
    ]) {
      if (branches.contains(candidate)) return candidate;
    }
    return branches.firstOrNull;
  }

  void _showCreationMessage(WorkspaceCreationResult creation) {
    final message = creation.setupLaunchError != null
        ? 'Workspace created, but setup could not start'
        : creation.hasSetupWarnings
        ? 'Workspace created with setup warnings'
        : creation.parentLinkError != null
        ? 'Workspace created, but parent link failed'
        : 'Workspace created';
    ScaffoldMessenger.of(context)
        .showSnackBar(SnackBar(content: MobileText(message)));
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const MobileText('New Workspace')),
      body: SafeArea(child: _buildForm(context)),
    );
  }

  void _openWorkspace(WorkspaceCreationResult creation) {
    Navigator.of(context).pushReplacement(
      MaterialPageRoute<void>(
        builder: (_) => WorkspaceTabsScreen(
          hostId: widget.hostId,
          workspace: creation.workspace,
        ),
      ),
    );
  }
}

extension<T> on List<T> {
  T? get firstOrNull => isEmpty ? null : first;
}
