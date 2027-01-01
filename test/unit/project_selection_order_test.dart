import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/projects/domain/project_selection_order.dart';
import 'package:flutter_test/flutter_test.dart';

Project _project(String id, String name) => Project(
  id: id,
  name: name,
  repoPath: '/repos/$id',
  createdAt: DateTime.utc(2026),
  updatedAt: DateTime.utc(2026),
);

void main() {
  test('projects are ordered by name without regard to case', () {
    final projects = [
      _project('1', 'charlie'),
      _project('2', 'Bravo'),
      _project('3', 'alpha'),
    ];
    expect(sortProjectsForSelection(projects).map((project) => project.name), [
      'alpha',
      'Bravo',
      'charlie',
    ]);
    expect(projects.first.name, 'charlie');
  });

  test('projects of the same name are ordered by id', () {
    final projects = [
      _project('b', 'Alera'),
      _project('c', 'alera'),
      _project('a', 'Alera'),
    ];
    expect(sortProjectsForSelection(projects).map((project) => project.id), [
      'a',
      'b',
      'c',
    ]);
  });
}
