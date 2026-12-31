import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_shared/selection_order.dart';

List<ProjectSummary> sortProjectsForSelection(
  Iterable<ProjectSummary> projects,
) {
  return sortByNameThenId(
    projects,
    nameOf: (project) => project.name,
    idOf: (project) => project.id,
  );
}

int compareProjectsForSelection(ProjectSummary left, ProjectSummary right) {
  return compareByNameThenId(
    left,
    right,
    nameOf: (project) => project.name,
    idOf: (project) => project.id,
  );
}
