// The root ProviderScope is constructed by appScope or deferred bootstrap.
// First-frame detached previews have no Riverpod consumers.
// ignore_for_file: missing_provider_scope

import 'dart:async';
import 'dart:io';

import 'package:alera/src/app/app.dart';
import 'package:alera/src/features/workbench/application/detached_tab_window_service.dart';
import 'package:alera/src/features/workbench/application/detached_tab_bootstrap.dart';
import 'package:alera/src/features/workbench/presentation/detached_tab_child_app.dart';
import 'package:alera/src/features/workbench/presentation/shared_engine_detached_tab_window.dart';
import 'package:window_manager/window_manager.dart' hide WindowOptions;
import 'package:alera/src/app/resource_manager_terminal_composition.dart';
import 'package:alera/src/app/runtime_host_window_exit_composition.dart';
import 'package:alera/src/app/web_preview_window_close_composition.dart';
import 'package:alera/src/app/terminal_runtime_composition.dart';
import 'package:alera/src/features/app_window/infra/app_window_bootstrap.dart';
import 'package:alera/src/rust/frb_generated.dart';
import 'package:alera/src/shared/infra/logging/app_logger.dart';
import 'package:alera/src/shared/infra/logging/global_error_handlers.dart';
import 'package:alera/src/shared/infra/logging/logging_provider_observer.dart';
import 'package:alera/src/shared/infra/performance/performance_trace.dart';
import 'package:alera/src/shared/infra/performance/primary_startup.dart';
import 'package:alera/src/shared/infra/performance/startup_trace.dart';
import 'package:alera/src/shared/infra/storage/drift_database.dart';
import 'package:alera/src/shared/infra/storage/storage_providers.dart';
import 'package:code_forge/code_forge.dart' as code_forge;
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:ghostty_vte_flutter/ghostty_vte_flutter.dart';
import 'package:logging/logging.dart';
import 'package:multiview_desktop/multiview_desktop.dart';

/// Existing explicit enable switch is kept for users with old launchers.
const sharedEngineTabsCompatFlag = '--alera-shared-engine-tabs';

/// Explicit recovery switch for Windows users who need the original
/// per-process detached windows. Editor and Terminal both use a separate
/// process when this flag is present. Git Diff, PDF and other types use that
/// process even when the shared engine is on.
const legacyDetachedTabsFlag = '--alera-legacy-detached-tabs';

/// Anchor options for [runMultiApp].
///
/// [WindowOptions] defaults `alignment` to [Alignment.center]. Multiview
/// applies that to the runner window after [bootstrapAppWindowBeforeRunApp]
/// has already restored the saved frame. The center call keeps the restored
/// size and replaces the saved origin. A null alignment leaves that frame
/// where it was saved. The same value is the global default so a child that
/// passes a null alignment is not merged back to center.
const WindowOptions sharedEngineMainWindowOptions = WindowOptions(
  alignment: null,
);

/// Windows Terminal windows share the Flutter engine with the main window.
/// Compile with `--dart-define=ALERA_EXPERIMENTAL_SHARED_TERMINAL_TABS=false`
/// to keep Terminal on the child-process path. This does not change
/// [shouldUseSharedEngineTabsInvocation]: `--alera-legacy-detached-tabs` still
/// uses a separate process for every tab, including Terminal.
const experimentalSharedTerminalTabs = bool.fromEnvironment(
  'ALERA_EXPERIMENTAL_SHARED_TERMINAL_TABS',
  defaultValue: true,
);

/// Must exactly match ShouldUseSharedEngineTabs in Windows runner/main.cpp.
/// Default Windows primary launch uses one Flutter Engine; independent
/// detached child processes and unknown arguments retain the legacy behavior.
bool shouldUseSharedEngineTabsInvocation(
  List<String> args, {
  required bool isWindows,
}) =>
    isWindows &&
    (args.isEmpty ||
        (args.length == 1 && args.single == sharedEngineTabsCompatFlag));

Future<void> main(List<String> args) async {
  StartupTrace.instance.mark('main.enter');
  await runZonedGuarded<Future<void>>(() => _bootstrap(args), (error, stack) {
    StartupTrace.instance.mark('zone.error.${error.runtimeType}');
    recordZoneError(error, stack);
  });
}

Future<void> _bootstrap(List<String> args) async {
  AleraPerformanceTrace.startStartup();
  StartupTrace.instance.mark('widgets.initialize.begin');
  WidgetsFlutterBinding.ensureInitialized();
  StartupTrace.instance.mark('widgets.initialize.ok');
  AleraPerformanceTrace.mark('widgets_initialized');

  final detachedArgs = DetachedTabLaunchArguments.parse(args);
  if (detachedArgs != null) {
    // Connect before Rust/SQLite initialization: the native HWND used to
    // remain invisible until *all* of that work finished. Flutter can paint
    // a small initial scene immediately and finish native initialization
    // while the user sees which tab is opening.
    final client = await DetachedTabWindowClient.connect(detachedArgs);
    // The Win32 runner already has a usable HWND and temporary Alera title.
    // Defer plugin window setup until after the first visible Flutter frame.
    AleraPerformanceTrace.recordFirstFrame();
    // The lightweight first-paint preview owns no providers; the content
    // app installs its ProviderScope during deferred initialization.
    runApp(DetachedTabStartupApp(title: client.descriptor.tab.title));
    WidgetsBinding.instance.addPostFrameCallback((_) {
      AleraPerformanceTrace.mark('detached_preview_first_frame');
      client.loading();
      unawaited(_finishDetachedTabInitialization(client));
    });
    return;
  }
  // Logging comes up before anything that can fail. It used to run after both
  // Rust initializations, so a failure in either went to a console a packaged
  // build does not have, and was lost.
  await StartupTrace.instance.measure('logger.configure', AppLogger.configure);
  installGlobalErrorHandlers();
  StartupTrace.instance.mark('logger.handlers.installed');

  // Privacy portable build: do not initialize the Sentry SDK at all.
  await _startApp(
    sharedEngineTabs: shouldUseSharedEngineTabsInvocation(
      args,
      isWindows: Platform.isWindows,
    ),
  );
}

Future<void> _finishDetachedTabInitialization(
  DetachedTabWindowClient client,
) async {
  AleraDatabase? childDatabase;
  final elapsed = Stopwatch()..start();
  try {
    installGlobalErrorHandlers();
    // File-backed logging, window plugin setup, both independent Rust
    // engines and SQLite now start together, without serializing the cold
    // Rust/DB path behind a platform directory lookup for the log sink.
    childDatabase = await initializeDetachedTabDependencies<AleraDatabase>(
      kind: client.descriptor.tab.kind,
      configureLogging: () => AleraPerformanceTrace.measureAsync(
        'detached_logger_init',
        AppLogger.configure,
      ),
      initializeWindow: () =>
          AleraPerformanceTrace.measureAsync('detached_window_setup', () async {
            await windowManager.ensureInitialized();
            await windowManager.setTitle(
              'Alera - ${client.descriptor.tab.title}',
            );
          }),
      initializeAleraRust: () => AleraPerformanceTrace.measureAsync(
        'detached_alera_rust_init',
        RustLib.init,
      ),
      initializeCodeForge: () => AleraPerformanceTrace.measureAsync(
        'detached_code_forge_rust_init',
        code_forge.RustLib.init,
      ),
      openDatabase: () => AleraPerformanceTrace.measureAsync(
        'detached_database_open',
        openAleraDb,
      ),
      closeDatabase: (database) => database.close(),
    );
    // Keep the synchronous provider contract for the actual editor widget.
    // Only the lightweight initial frame is rendered without the database.
    final readyDatabase = childDatabase;
    await windowManager.setPreventClose(true);
    Logger('DetachedTabStartup')
        .info('Native tab initialized in ${elapsed.elapsedMilliseconds}ms');
    runApp(
      ProviderScope(
        observers: const <ProviderObserver>[LoggingProviderObserver()],
        overrides: [
          resourceManagerTerminalBindingOverride(),
          terminalRuntimeBindingOverride(),
          terminalSessionTitleSourceOverride(),
          runtimeHostWindowExitOverride(),
          webPreviewWindowCloseOverride(),
          aleraDatabaseProvider.overrideWith((ref) {
            ref.onDispose(() async {
              await readyDatabase.close();
            });
            return readyDatabase;
          }),
        ],
        child: DetachedTabChildApp(client: client),
      ),
    );
    WidgetsBinding.instance.addPostFrameCallback((_) {
      AleraPerformanceTrace.mark('detached_content_first_frame');
      client.ready();
    });
  } catch (error, stackTrace) {
    Logger('DetachedTabStartup').warning(
      'Failed after ${elapsed.elapsedMilliseconds}ms',
      error,
      stackTrace,
    );
    try {
      client.failed();
    } catch (_) {
      // The parent may already have closed the launch socket.
    }
    // The coordinator already closes a DB opened during a failed parallel
    // task. This only covers failures after a fully successful bootstrap
    // (for example setPreventClose or building the actual app).
    await childDatabase?.close();
    // Failed launch previews similarly do not access Riverpod providers.
    runApp(
      DetachedTabStartupApp(title: client.descriptor.tab.title, failed: true),
    );
  }
}

Future<void> _startApp({bool sharedEngineTabs = false}) async {
  StartupTrace.instance.mark(
    sharedEngineTabs ? 'primary.shared.begin' : 'primary.single.begin',
  );
  // Both Rust engines and desktop window/SQLite restore are independent.
  // Do not serialize all three slow cold-start tasks before first Flutter
  // frame; detached Editor windows have already used the same safe pattern.
  final windowBootstrap =
      await initializePrimaryStartupDependencies<AppWindowBootstrapResult>(
        initializeAleraRust: () =>
            _traceStartupStep('main_alera_rust_init', () async {
              await RustLib.init();
              AleraPerformanceTrace.mark('alera_rust_initialized');
            }),
        initializeCodeForge: () =>
            _traceStartupStep('main_code_forge_rust_init', () async {
              await code_forge.RustLib.init();
              AleraPerformanceTrace.mark('code_forge_rust_initialized');
            }),
        restoreWindow: () =>
            _traceStartupStep('main_window_database_restore', () async {
              final result = await bootstrapAppWindowBeforeRunApp();
              AleraPerformanceTrace.mark('window_bootstrapped');
              return result;
            }),
        closeWindowOnFailure: (window) async {
          await window.database?.close();
        },
      );
  AleraPerformanceTrace.mark('primary_bootstrap_ready');
  StartupTrace.instance.mark('primary.dependencies.ok');
  await _traceStartupStep('main_ghostty_init', initializeGhosttyVteWeb);
  AleraPerformanceTrace.mark('ghostty_initialized');
  AleraPerformanceTrace.recordFirstFrame();
  WidgetsBinding.instance.addPostFrameCallback((_) {
    StartupTrace.instance.mark('primary.first_frame');
  });

  Widget appScope(Widget child) => ProviderScope(
    observers: const <ProviderObserver>[LoggingProviderObserver()],
    overrides: [
      resourceManagerTerminalBindingOverride(),
      terminalRuntimeBindingOverride(),
      terminalSessionTitleSourceOverride(),
      runtimeHostWindowExitOverride(),
      webPreviewWindowCloseOverride(),
      if (windowBootstrap.database case final db?)
        aleraDatabaseProvider.overrideWith((ref) {
          ref.onDispose(() async {
            await db.close();
          });
          // The desktop bootstrap already opened the database. Returning it
          // synchronously keeps dependent providers out of AsyncLoading on
          // their first build while preserving the FutureProvider contract.
          return db;
        }),
    ],
    child: child,
  );

  if (sharedEngineTabs) {
    StartupTrace.instance.mark('primary.run_multi_app.begin');
    // All Flutter Views must share the *same* root ProviderScope. Creating a
    // ProviderScope per child would silently duplicate EditorSessionRegistry,
    // Rust-backed runtime state and the SQLite owner.
    final windows = SharedEngineDetachedTabWindows(
      experimentalTerminalTabs: experimentalSharedTerminalTabs,
    );
    detachedTabWindows.useExperimentalSharedBackend(windows);
    runMultiApp(
      home: (_, _) => const AleraApp(),
      globalScope: appScope,
      config: MultiAppConfig(
        observers: <WindowObserver>[windows],
        mainWindowOptions: sharedEngineMainWindowOptions,
        globalWindowOptions: sharedEngineMainWindowOptions,
        generalParams: MultiPlatformParams(
          closeMode: CloseMode.softCascade,
          animation: ViewAnimationConfig.disabled,
        ),
      ),
    );
  } else {
    // The custom appScope function wraps AleraApp with ProviderScope.
    StartupTrace.instance.mark('primary.run_app.begin');
    runApp(appScope(const AleraApp()));
  }
  AleraPerformanceTrace.mark('run_app_called');
  StartupTrace.instance.mark('primary.run_app.returned');
}

Future<T> _traceStartupStep<T>(String name, Future<T> Function() action) =>
    StartupTrace.instance.measure(
      name,
      () => AleraPerformanceTrace.measureAsync(name, action),
    );
