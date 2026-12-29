import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final at = DateTime.utc(2026);

  test('only a Git project supports linked workspaces', () {
    Project project(ProjectKind kind) => Project(
      id: 'project-1',
      name: 'Project',
      repoPath: '/work',
      createdAt: at,
      updatedAt: at,
      kind: kind,
    );
    expect(project(ProjectKind.folder).isFolder, isTrue);
    expect(project(ProjectKind.folder).supportsLinkedWorkspaces, isFalse);
    expect(project(ProjectKind.gitRepository).isFolder, isFalse);
    expect(project(ProjectKind.gitRepository).supportsLinkedWorkspaces, isTrue);
  });

  test('a blank parent id is no parent', () {
    Workspace workspace(String? parent) => Workspace(
      id: 'workspace-1',
      projectId: 'project-1',
      name: 'Workspace',
      path: '/work',
      createdAt: at,
      updatedAt: at,
      kind: WorkspaceKind.linked,
      status: WorkspaceStatus.active,
      parentWorkspaceId: parent,
    );
    expect(workspace('parent').hasParentWorkspace, isTrue);
    expect(workspace(' ').hasParentWorkspace, isFalse);
    expect(workspace(null).hasParentWorkspace, isFalse);
  });
}
