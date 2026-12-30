import 'package:alera_mobile/src/features/runtime/domain/project_selection_order.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('projects sort alphabetically without mutating the source list', () {
    final projects = <ProjectSummary>[
      _project(id: 'zulu', name: 'zulu'),
      _project(id: 'alera-lower', name: 'alera'),
      _project(id: 'orca', name: 'Orca'),
      _project(id: 'alera-upper', name: 'Alera'),
      _project(id: 'alera-first', name: 'Alera'),
    ];

    final sorted = sortProjectsForSelection(projects);

    expect(sorted.map((project) => project.id), <String>[
      'alera-first',
      'alera-upper',
      'alera-lower',
      'orca',
      'zulu',
    ]);
    expect(projects.map((project) => project.id), <String>[
      'zulu',
      'alera-lower',
      'orca',
      'alera-upper',
      'alera-first',
    ]);
  });

}

ProjectSummary _project({required String id, required String name}) {
  return ProjectSummary(id: id, name: name, repoPath: '/repo/$id');
}
