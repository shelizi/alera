import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera_shared/selection_order.dart';

List<Project> sortProjectsForSelection(Iterable<Project> projects) {
  return sortByNameThenId(
    projects,
    nameOf: (project) => project.name,
    idOf: (project) => project.id,
  );
}

int compareProjectsForSelection(Project left, Project right) {
  return compareByNameThenId(
    left,
    right,
    nameOf: (project) => project.name,
    idOf: (project) => project.id,
  );
}
