// Runtime services are owned by the Riverpod provider lifecycle, not
// serialized/compared as immutable state objects.
// ignore_for_file: unsupported_provider_value

import 'dart:async';

import 'package:alera/src/features/agent_status/application/agent_status_controller.dart';
import 'package:alera/src/features/command_terminal/domain/command_terminal_request.dart';
import 'package:alera/src/features/projects/application/project_providers.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/runtime_host/application/runtime_host_lifecycle_providers.dart';
import 'package:alera/src/features/runtime_host/application/runtime_host_settings_config.dart';
import 'package:alera/src/features/workbench/application/terminal_agent_identity_sync.dart';
import 'package:alera/src/features/workbench/application/terminal_runtime_bindings.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/application/workbench_listing.dart';
import 'package:alera/src/features/workbench/application/workspace_agent_status_projection.dart';
import 'package:alera/src/features/workbench/application/workbench_repository.dart';
import 'package:alera/src/features/workbench/application/workbench_terminal_tab_transfer_coordinator.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/application/workbench_tab_acknowledgements.dart';
import 'package:alera/src/features/workbench/application/workbench_view_prefs_repository.dart';
import 'package:alera/src/features/workbench/application/workspace_activity_controller.dart';
import 'package:alera/src/features/workbench/application/workspace_activity_repository.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/application/workspace_graph_repository.dart';
import 'package:alera/src/features/workbench/application/workspace_operation_progress_controller.dart';
import 'package:alera/src/features/workbench/application/workspace_search_service.dart';
import 'package:alera/src/features/workbench/application/workspace_service.dart';
import 'package:alera/src/features/workbench/application/workspace_tab_service.dart';
import 'package:alera/src/features/workbench/application/worktree_setup_service.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/infra/drift_workbench_view_prefs_repository.dart';
import 'package:alera/src/features/workbench/infra/drift_workspace_activity_repository.dart';
import 'package:alera/src/features/workbench/infra/runtime_workspace_activity_repository.dart';
import 'package:alera/src/features/workbench/infra/runtime_workbench_view_prefs_repository.dart';
import 'package:alera/src/features/workbench/infra/alera_cli_terminal_shim.dart';
import 'package:alera/src/features/workbench/infra/runtime_managed_workspace_client.dart';
import 'package:alera/src/features/workbench/infra/runtime_workspace_graph_repository.dart';
import 'package:alera/src/features/workbench/infra/runtime_workbench_repository.dart';
import 'package:alera/src/features/workbench/infra/runtime_terminal_tab_transfer_port.dart';
import 'package:alera/src/features/workbench/infra/file_workbench_terminal_transfer_journal.dart';
import 'package:alera/src/features/workbench/infra/runtime_terminal_transfer_capability.dart';
import 'package:alera/src/features/workbench/infra/terminal_host/terminal_host_client.dart';
import 'package:alera/src/features/workbench/infra/terminal_shell_startup_preparer.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:alera/src/shared/infra/process/process_providers.dart';
import 'package:alera/src/shared/infra/process/process_runner.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera/src/shared/infra/runtime/runtime_state_migration.dart';
import 'package:alera/src/shared/infra/storage/storage_providers.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

export 'package:alera/src/features/workbench/application/terminal_runtime_bindings.dart'
    show
        terminalRuntimeBindingsProvider,
        terminalRuntimeLifecycleProvider,
        terminalRuntimeCoordinationProvider,
        terminalRuntimeFocusProvider;

part 'workbench_providers.g.dart';

/// Cross-project terminal moves use one atomic host transaction; these ports
/// are separate from the ordinary tab/layout repository to avoid unsafe
/// fallback writes on older sidecars.
final workbenchTerminalTransferPortProvider =
    Provider<WorkbenchTerminalTabTransferPort>((ref) {
      return RuntimeTerminalTabTransferPort(
        repository: ref.watch(workbenchRepositoryProvider),
        client: ref.watch(runtimeHostClientProvider),
      );
    });

final workbenchTerminalTransferJournalProvider =
    Provider<WorkbenchTerminalTransferJournal>(
      (ref) => const FileWorkbenchTerminalTransferJournal(),
    );

final workbenchTerminalTransferCoordinatorProvider =
    Provider<WorkbenchTerminalTabTransferCoordinator>((ref) {
      return WorkbenchTerminalTabTransferCoordinator(
        ref.watch(workbenchTerminalTransferPortProvider),
        journal: ref.watch(workbenchTerminalTransferJournalProvider),
      );
    });

final workbenchTerminalTransferAvailabilityProvider = FutureProvider<bool>(
  (ref) => RuntimeTerminalTransferCapability.supportsLiveTransfer(
    ref.watch(runtimeHostClientProvider),
  ),
);

@Riverpod(keepAlive: true)
WorkbenchRepository workbenchRepository(Ref ref) {
  return RuntimeWorkbenchRepository(
    ref.watch(runtimeHostClientProvider),
    beforeAccess: ref.watch(runtimeStateMigrationProvider).ensureMigrated,
    coalescer: ref.watch(runtimeChangeCoalescerProvider),
  );
}

@Riverpod(keepAlive: true)
WorkspaceGraphRepository workspaceGraphRepository(Ref ref) {
  return RuntimeWorkspaceGraphRepository(
    ref.watch(runtimeHostClientProvider),
    beforeAccess: ref.watch(runtimeStateMigrationProvider).ensureMigrated,
  );
}

@Riverpod(keepAlive: true)
WorkbenchViewPrefsRepository workbenchViewPrefsRepository(Ref ref) {
  final dbAsync = ref.watch(aleraDatabaseProvider);
  final db = dbAsync.requireValue;
  return RuntimeWorkbenchViewPrefsRepository(
    client: ref.watch(runtimeHostClientProvider),
    legacyRepository: DriftWorkbenchViewPrefsRepository(db),
    beforeAccess: ref.watch(runtimeStateMigrationProvider).ensureMigrated,
  );
}

// Keep the projection cache across recomputations of the row-list provider.
final _workspaceAgentRunCacheProvider =
    Provider<WorkspaceAgentRunProjectionCache>(
      (ref) => WorkspaceAgentRunProjectionCache(),
    );

/// The sidebar row list, recomputed once per state change instead of once per
/// widget rebuild. Filtering and sorting stay out of widget build methods.
@Riverpod(keepAlive: true)
List<WorkbenchSidebarRow> workbenchSidebarRows(Ref ref) {
  final state = ref.watch(
    workbenchControllerProvider.select(
      (state) => (
        activeWorkspaceId: state.activeWorkspaceId,
        layoutByWorkspace: state.layoutByWorkspace,
        sections: state.sections,
        projects: state.projects,
        searchQuery: state.searchQuery,
        tabsByWorkspace: state.tabsByWorkspace,
        viewPrefs: state.viewPrefs,
        workspacesByProject: state.workspacesByProject,
      ),
    ),
  );
  return buildSidebarRows(
    WorkbenchState(
      activeWorkspaceId: state.activeWorkspaceId,
      sections: state.sections,
      projects: state.projects,
      workspacesByProject: state.workspacesByProject,
      tabsByWorkspace: state.tabsByWorkspace,
      layoutByWorkspace: state.layoutByWorkspace,
      viewPrefs: state.viewPrefs,
      searchQuery: state.searchQuery,
    ),
    agentStatuses: ref.watch(agentStatusControllerProvider),
    agentIdentities: ref.watch(terminalAgentIdentitiesProvider),
    agentRunCache: ref.watch(_workspaceAgentRunCacheProvider),
    lastActivityByWorkspaceId: ref.watch(workspaceActivityControllerProvider),
    acknowledgedCompletions: ref.watch(
      workbenchTabCompletionAcknowledgementsControllerProvider,
    ),
    leavingWorkspaceIds: ref
        .watch(
          // A joined text compares by value, so a new step rebuilds no rows.
          workspaceOperationProgressControllerProvider.select(
            (progress) => (progress.keys.toList()..sort()).join('\n'),
          ),
        )
        .split('\n')
        .toSet(),
  );
}

/// Rechecks the terminal memory budget when the active workspace changes.
@Riverpod(keepAlive: true)
void terminalRuntimeActiveWorkspaceCoordinator(Ref ref) {
  final runtime = ref.watch(terminalRuntimeCoordinationProvider);
  ref.listen<String?>(
    workbenchControllerProvider.select((state) => state.activeWorkspaceId),
    (previous, next) => runtime.setActiveWorkspace(next),
    fireImmediately: true,
  );
}

@Riverpod(keepAlive: true)
WorkspaceActivityRepository workspaceActivityRepository(Ref ref) {
  final dbAsync = ref.watch(aleraDatabaseProvider);
  final db = dbAsync.requireValue;
  return RuntimeWorkspaceActivityRepository(
    client: ref.watch(runtimeHostClientProvider),
    legacyRepository: DriftWorkspaceActivityRepository(db),
    beforeAccess: ref.watch(runtimeStateMigrationProvider).ensureMigrated,
  );
}

/// Seeds [WorkspaceActivityController] from shared runtime state, merging the
/// legacy Drift timestamps during migration.
@Riverpod(keepAlive: true)
void workspaceActivityPersistenceCoordinator(Ref ref) {
  final repository = ref.watch(workspaceActivityRepositoryProvider);
  unawaited(
    ref
        .read(workspaceActivityControllerProvider.notifier)
        .attachRepository(repository)
        .catchError((_) {}),
  );
}

@Riverpod(keepAlive: true)
WorkspaceTabService workspaceTabService(Ref ref) {
  return WorkspaceTabService(
    repository: ref.watch(workbenchRepositoryProvider),
  );
}

@Riverpod(keepAlive: true)
WorkspaceFileService workspaceFileService(Ref ref) {
  final service = WorkspaceFileService();

  void warmActiveWorkspace() {
    final workspace = ref.read(workbenchControllerProvider).activeWorkspace;
    if (workspace == null) {
      return;
    }
    final excludedDirectories = ref
        .read(settingsControllerProvider)
        .editor
        .quickOpenExcludedDirectories;
    unawaited(
      service
          .warmQuickOpenSession(
            workspacePath: workspace.path,
            excludedDirectories: excludedDirectories,
          )
          .catchError(_ignoreProviderAsyncError),
    );
  }

  ref.listen<(String?, String?)>(
    workbenchControllerProvider.select(
      (state) => (state.activeWorkspaceId, state.activeWorkspace?.path),
    ),
    (_, _) => warmActiveWorkspace(),
    fireImmediately: true,
  );
  ref.listen<String>(
    settingsControllerProvider.select(
      (settings) => settings.editor.quickOpenExcludedDirectories.join('\u0000'),
    ),
    (_, _) => warmActiveWorkspace(),
  );
  ref.onDispose(() => unawaited(service.dispose()));
  return service;
}

@Riverpod(keepAlive: true)
WorkspaceSearchService workspaceSearchService(Ref ref) {
  return const NativeWorkspaceSearchService();
}

@Riverpod(keepAlive: true)
ManagedWorkspaceRuntime? managedWorkspaceRuntime(Ref ref) {
  return RuntimeManagedWorkspaceClient(
    ref.watch(runtimeHostClientProvider),
    beforeAccess: ref.watch(runtimeStateMigrationProvider).ensureMigrated,
  );
}

@Riverpod(keepAlive: true)
AleraCliTerminalShimService aleraCliTerminalShimService(Ref ref) {
  return AleraCliTerminalShimService();
}

@Riverpod(keepAlive: true)
WorktreeSetupRunner worktreeSetupRunner(Ref ref) {
  return WorktreeSetupService(
    processRunner: UserProcessRunner(ref.watch(processRunnerProvider)),
  );
}

@Riverpod(keepAlive: true)
EditorSessionRegistry editorSessionRegistry(Ref ref) {
  final registry = EditorSessionRegistry();
  ref.onDispose(registry.dispose);
  return registry;
}

@Riverpod(keepAlive: true)
// This is an injected runtime service with a stable provider lifetime, not
// application state or a value that needs Riverpod's equality comparisons.
WorkspaceService workspaceService(Ref ref) {
  final override = ref.watch(
    settingsControllerProvider.select((s) => s.general.workspaceDirectory),
  );
  return WorkspaceService(
    repository: ref.watch(workbenchRepositoryProvider),
    projectService: ref.watch(projectServiceProvider),
    gitBackend: ref.watch(gitBackendProvider),
    workspaceRoot: WorkspaceRoot(override: override),
    projectConfigReader: ref.watch(projectConfigServiceProvider),
    worktreeSetupRunner: ref.watch(worktreeSetupRunnerProvider),
    managedRuntime: ref.watch(managedWorkspaceRuntimeProvider),
  );
}

@Riverpod(keepAlive: true)
TerminalHostClient terminalHostClient(Ref ref) {
  final settings = ref.read(settingsControllerProvider);
  final initialConfig = terminalHostConfigFor(
    settings.terminal,
    crashReporting: settings.diagnostics.crashReportingEnabled,
  );
  final client = ref.watch(socketTerminalHostClientProvider);
  unawaited(
    client.configure(initialConfig).catchError(_ignoreProviderAsyncError),
  );
  // Selected as a record so the comparison stays structural: TerminalHostConfig
  // has no value equality, so selecting it directly would reconfigure the host
  // on every unrelated settings write.
  ref.listen<(TerminalSettings, bool)>(
    settingsControllerProvider.select(
      (settings) =>
          (settings.terminal, settings.diagnostics.crashReportingEnabled),
    ),
    (_, next) {
      unawaited(
        client
            .configure(terminalHostConfigFor(next.$1, crashReporting: next.$2))
            .catchError(_ignoreProviderAsyncError),
      );
    },
  );
  return client;
}

@Riverpod(keepAlive: true)
void terminalHostWarmupCoordinator(Ref ref) {
  final client = ref.watch(terminalHostClientProvider);
  final lifecycle = ref.watch(runtimeHostLifecycleServiceProvider);
  final runtimeClient = ref.watch(socketTerminalHostClientProvider);
  unawaited(
    client
        .ensureStarted(
          config: terminalHostConfigFor(
            ref.read(settingsControllerProvider).terminal,
            crashReporting: ref
                .read(settingsControllerProvider)
                .diagnostics
                .crashReportingEnabled,
          ),
        )
        .then<void>((_) async {
          // A detached host can outlive the desktop app. Once attached, replace
          // a stale build only if a normal soft shutdown reports it is idle.
          await lifecycle.updateIfIdle();
          await runtimeClient.probeRuntimeStatus();
        })
        .catchError(_ignoreProviderAsyncError),
  );
}

@Riverpod(keepAlive: true)
TerminalShellStartupPreparer terminalShellStartupPreparer(Ref ref) {
  return AleraTerminalShellStartupPreparer();
}

@Riverpod(keepAlive: true)
void terminalRuntimeExitCoordinator(Ref ref) {
  final runtime = ref.watch(terminalRuntimeCoordinationProvider);
  final lifecycle = ref.watch(terminalRuntimeLifecycleProvider);
  final closingTabIds = <String>{};
  var disposed = false;

  Future<void> closeExitedTerminalTab(TerminalRuntimeExitEvent event) async {
    try {
      if (disposed) {
        return;
      }
      final state = ref.read(workbenchControllerProvider);
      final workspace = findWorkspaceById(state, event.workspaceId);
      final tabStillExists = state
          .tabsFor(event.workspaceId)
          .any((tab) => tab.id == event.tabId);
      if (workspace == null || !tabStillExists) {
        lifecycle.closeTab(event.tabId);
        return;
      }
      if (event.autoCloseOnSuccess && event.exitCode != 0) {
        return;
      }
      // The controller disposes the terminal handle alongside the tab record.
      await ref
          .read(workbenchControllerProvider.notifier)
          .closeWorkspaceTab(workspace: workspace, tabId: event.tabId);
    } catch (_) {
      // WorkbenchController records close failures in state; keep the tab so
      // the user is not left with a silently removed terminal on persistence errors.
    } finally {
      closingTabIds.remove(event.tabId);
    }
  }

  final subscription = runtime.exits.listen((event) {
    // A command terminal belongs to the dialog that opened it, not to the
    // workbench. Closing its session here would wipe the output the moment the
    // shell exited, which is exactly when the user wants to read it, and would
    // report agent and activity events against a synthetic workspace id.
    if (isCommandTerminalWorkspaceId(event.workspaceId)) {
      return;
    }
    if (disposed || !closingTabIds.add(event.tabId)) {
      return;
    }
    ref
        .read(agentStatusControllerProvider.notifier)
        .clearExitedTerminal(
          workspaceId: event.workspaceId,
          tabId: event.tabId,
        );
    ref
        .read(workspaceActivityControllerProvider.notifier)
        .recordActivity(event.workspaceId, DateTime.now().toUtc());
    unawaited(closeExitedTerminalTab(event));
  });

  final inputSource = runtime is TerminalRuntimeUserInputSource
      ? runtime as TerminalRuntimeUserInputSource
      : null;
  final inputSubscription = inputSource?.userInputWorkspaceIds.listen((
    workspaceId,
  ) {
    if (disposed || isCommandTerminalWorkspaceId(workspaceId)) {
      return;
    }
    ref
        .read(workspaceActivityControllerProvider.notifier)
        .recordActivity(workspaceId, DateTime.now().toUtc());
  });

  ref.onDispose(() {
    disposed = true;
    unawaited(subscription.cancel());
    unawaited(inputSubscription?.cancel());
  });
}

Workspace? findWorkspaceById(WorkbenchState state, String workspaceId) {
  for (final workspaces in state.workspacesByProject.values) {
    for (final workspace in workspaces) {
      if (workspace.id == workspaceId) {
        return workspace;
      }
    }
  }
  return null;
}

Project? findProjectById(WorkbenchState state, String projectId) {
  for (final project in state.projects) {
    if (project.id == projectId) {
      return project;
    }
  }
  return null;
}

WorkspaceTabRecord? findTabById(
  WorkbenchState state,
  String workspaceId,
  String tabId,
) {
  for (final tab in state.tabsFor(workspaceId)) {
    if (tab.id == tabId) {
      return tab;
    }
  }
  return null;
}

// coverage:ignore-start
/// Absorbs a failure from provider work started without awaiting it.
///
/// These must not surface as uncaught zone errors, but discarding them left the
/// workbench with no explanation for a host that never configured or a terminal
/// that never warmed up. Recorded at warning level rather than severe: the app
/// keeps working, it is the follow-up work that did not happen.
void _ignoreProviderAsyncError(Object error, StackTrace stackTrace) {
  Logger('WorkbenchProviders')
      .warning('background provider work failed', error, stackTrace);
}
// coverage:ignore-end
