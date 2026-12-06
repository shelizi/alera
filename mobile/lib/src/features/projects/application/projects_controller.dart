import 'dart:async';

import 'package:alera_mobile/src/features/projects/domain/project_management_models.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_selection_order.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_list_refresh_gate.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'projects_controller.g.dart';

class const ProjectManagementSnapshot({
  required final List<ProjectSummary> projects,
  required final List<ProjectCloneJob> cloneJobs,
  required final bool supported,
  final Object? source,
});

@riverpod
class ProjectsController extends _$ProjectsController {
  @override
  Future<ProjectManagementSnapshot> build(String hostId) async {
    var active = true;
    final gate = MobileListRefreshGate(() {
      if (active && ref.mounted) ref.invalidateSelf();
    });
    ref.onDispose(() {
      active = false;
      gate.dispose();
    });
    final client = await watchHostConnection(ref, hostId);
    if (active && ref.mounted) {
      final subscription = client.events.listen((event) {
        if (active &&
            ref.mounted &&
            const {
              'projectsChanged',
              'workspacesChanged',
              'projectCloneJobsChanged',
              'projectConfigsChanged',
            }.contains(event.name)) {
          gate.changed(coalesce: event.name == 'projectCloneJobsChanged');
        }
      });
      ref.onDispose(subscription.cancel);
    }
    try {
      final (projects, jobs) = await (
        client.listProjects(),
        client.supportsProjectManagement
            ? client.listProjectCloneJobs()
            : Future.value(const <ProjectCloneJob>[]),
      ).wait;
      return ProjectManagementSnapshot(
        projects: sortProjectsForSelection(projects),
        cloneJobs: jobs,
        supported: client.supportsProjectManagement,
        source: client,
      );
    } finally {
      gate.settled();
    }
  }

  Future<ProjectRegistrationResult> registerProject({
    required String path,
    String? name,
  }) async {
    final client = await ref.read(
      hostConnectionControllerProvider(hostId).future,
    );
    final result = await client.registerProject(path: path, name: name);
    ref.invalidateSelf();
    return result;
  }

  Future<ProjectSummary> renameProject(String id, String name) async {
    final client = await ref.read(
      hostConnectionControllerProvider(hostId).future,
    );
    final project = await client.renameProject(id, name);
    ref.invalidateSelf();
    return project;
  }

  Future<ProjectRemovalPreview> previewRemoval(String id) async {
    final client = await ref.read(
      hostConnectionControllerProvider(hostId).future,
    );
    return client.previewProjectRemoval(id);
  }

  Future<void> removeProject(String id) async {
    final client = await ref.read(
      hostConnectionControllerProvider(hostId).future,
    );
    await client.removeProject(id);
    ref.invalidateSelf();
  }

  Future<ProjectCloneJob> startClone({
    required String url,
    required String parentPath,
    required String directoryName,
    String? name,
  }) async {
    final client = await ref.read(
      hostConnectionControllerProvider(hostId).future,
    );
    final job = await client.startProjectClone(
      url: url,
      parentPath: parentPath,
      directoryName: directoryName,
      name: name,
    );
    ref.invalidateSelf();
    return job;
  }

  Future<void> cancelClone(String id) async {
    final client = await ref.read(
      hostConnectionControllerProvider(hostId).future,
    );
    await client.cancelProjectClone(id);
    ref.invalidateSelf();
  }
}

class const HostDirectoryBrowserData({
  required final List<HostDirectoryRoot> roots,
  final HostDirectoryListing? listing,
});

@riverpod
class HostDirectoryBrowserController extends _$HostDirectoryBrowserController {
  @override
  Future<HostDirectoryBrowserData> build(String hostId) async {
    final client = await watchHostConnection(ref, hostId);
    return HostDirectoryBrowserData(roots: await client.hostDirectoryRoots());
  }

  Future<void> open(String path) async {
    final previous = state.value;
    state = const AsyncLoading();
    state = await AsyncValue.guard(() async {
      final client = await ref.read(
        hostConnectionControllerProvider(hostId).future,
      );
      return HostDirectoryBrowserData(
        roots: previous?.roots ?? await client.hostDirectoryRoots(),
        listing: await client.listHostDirectory(path),
      );
    });
  }

  void showRoots() {
    final current = state.value;
    if (current != null) {
      state = AsyncData(HostDirectoryBrowserData(roots: current.roots));
    }
  }
}
