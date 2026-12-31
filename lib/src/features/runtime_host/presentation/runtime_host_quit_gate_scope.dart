import 'dart:async';

import 'package:alera/src/design_system/layout/alera_choice_dialog.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/features/app_window/application/app_window_platform.dart';
import 'package:alera/src/features/app_window/application/app_window_providers.dart';
import 'package:alera/src/features/runtime_host/application/runtime_host_lifecycle_providers.dart';
import 'package:alera/src/features/runtime_host/domain/runtime_host_quit_decision.dart';
import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/workbench/application/detached_tab_window_service.dart';
import 'package:alera/src/features/workbench/application/unsaved_editors_quit_guard.dart';
import 'package:alera/src/features/workbench/application/workbench_providers.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/shared/infra/storage/storage_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Binds the runtime stop-on-quit gate once the app database is ready.
class const RuntimeHostQuitGateScope({super.key, required final Widget child})
    extends ConsumerStatefulWidget {
  @override
  ConsumerState<RuntimeHostQuitGateScope> createState() =>
      _RuntimeHostQuitGateScopeState();
}

class _RuntimeHostQuitGateScopeState
    extends ConsumerState<RuntimeHostQuitGateScope> {
  static const MethodChannel _sharedEngineCloseChannel = MethodChannel(
    'dev.leynier.alera/detached_tabs',
  );
  bool _bound = false;
  bool _sharedCloseHandlerRegistered = false;
  late final EditorSessionRegistry _editorSessions;

  @override
  void initState() {
    super.initState();
    _editorSessions = ref.read(editorSessionRegistryProvider)
      ..exitConfirmation = _confirmUnsavedEditors;
    if (detachedTabWindows.hasExperimentalSharedBackend) {
      _sharedEngineCloseChannel.setMethodCallHandler(_handleNativeMainClose);
      _sharedCloseHandlerRegistered = true;
    }
  }

  Future<void> _handleNativeMainClose(MethodCall call) async {
    if (call.method != 'mainCloseRequested') {
      throw MissingPluginException(
        'Unexpected native close method: ${call.method}',
      );
    }
    if (!mounted || !_bound) return;
    // The runner vetoes native WM_CLOSE until Alera's normal lifecycle
    // coordinator can apply hide-on-close and the async quit/save gate.
    ref.read(appWindowLifecycleCoordinatorProvider).onWindowClose();
  }

  @override
  void dispose() {
    if (_editorSessions.exitConfirmation == _confirmUnsavedEditors) {
      _editorSessions.exitConfirmation = null;
    }
    if (_sharedCloseHandlerRegistered) {
      _sharedEngineCloseChannel.setMethodCallHandler(null);
    }
    super.dispose();
  }

  Future<bool> _closeGate() async {
    var visualQuitCommitted = false;
    try {
      if (!await _confirmUnsavedEditors()) return false;
      final keepRuntimeOpen = ref
          .read(settingsControllerProvider)
          .terminal
          .keepRuntimeOpenOnAppQuit;
      return await ref
          .read(runtimeHostLifecycleServiceProvider)
          .prepareAppQuit(
            keepRuntimeOpen: keepRuntimeOpen,
            confirmBusyQuit: _confirmBusyQuit,
            onBusyQuitCommitted: () {
              visualQuitCommitted = true;
              _commitVisualQuit();
            },
          );
    } catch (_) {
      if (visualQuitCommitted) {
        _restoreAfterFailedCommittedQuit();
      }
      rethrow;
    }
  }

  void _commitVisualQuit() {
    if (!mounted) {
      return;
    }
    final window = ref.read(appWindowControllerProvider);
    // Do not await visibility verification. The native hide request is sent
    // immediately while runtime teardown continues behind the hidden window.
    unawaited(window.hide().catchError((Object _) {}));
  }

  void _restoreAfterFailedCommittedQuit() {
    if (!mounted) {
      return;
    }
    final window = ref.read(appWindowControllerProvider);
    unawaited(window.show().catchError((Object _) {}));
  }

  Future<bool> _confirmUnsavedEditors() async {
    final files = _editorSessions.unsavedFiles();
    return const UnsavedEditorsQuitGuard().confirm(
      tabIds: files.keys,
      isDirty: _editorSessions.isDirty,
      ask: (dirtyTabIds) => _askAboutUnsavedEditors(<String>[
        for (final tabId in dirtyTabIds) files[tabId]!,
      ]),
      save: (tabId) => _editorSessions.saveTab(
        tabId,
        ref.read(workspaceFileServiceProvider),
      ),
      onSaveFailure: (error) {
        AleraToast.publish(
          message: 'Could not save Editor: $error',
          tone: AleraToastTone.error,
        );
      },
    );
  }

  Future<UnsavedEditorsChoice> _askAboutUnsavedEditors(
    List<String> names,
  ) async {
    if (!mounted) return UnsavedEditorsChoice.cancel;
    await _showWindowForQuitConfirmation();
    if (!mounted) return UnsavedEditorsChoice.cancel;
    final choice = await showDialog<UnsavedEditorsChoice>(
      context: context,
      barrierDismissible: false,
      builder: (_) => AleraChoiceDialog<UnsavedEditorsChoice>(
        title: names.length == 1
            ? 'Close Unsaved Editor?'
            : 'Close Unsaved Editors?',
        message: names.length == 1
            ? '${names.first} has unsaved changes.'
            : '${names.length} editor tabs have unsaved changes.',
        primaryLabel: 'Save',
        primaryValue: .save,
        secondaryLabel: "Don't Save",
        secondaryValue: .discard,
        destructiveSecondary: true,
        stackedActions: true,
      ),
    );
    return choice ?? UnsavedEditorsChoice.cancel;
  }

  Future<RuntimeHostQuitDecision> _confirmBusyQuit({
    required String title,
    required String message,
  }) async {
    if (!mounted) {
      return RuntimeHostQuitDecision.cancel;
    }
    // Tray Quit can fire while the window is hidden. The confirmation dialog
    // is in-window, so the window has to be visible first.
    await _showWindowForQuitConfirmation();
    if (!mounted) {
      return RuntimeHostQuitDecision.cancel;
    }
    final decision = await showDialog<RuntimeHostQuitDecision>(
      context: context,
      builder: (_) => AleraChoiceDialog<RuntimeHostQuitDecision>(
        title: title,
        message: message,
        primaryLabel: 'Quit And Leave Runtime Open',
        primaryValue: .leaveRuntimeOpen,
        secondaryLabel: 'Force Stop And Quit',
        secondaryValue: .forceStop,
        destructiveSecondary: true,
        stackedActions: true,
      ),
    );
    return decision ?? RuntimeHostQuitDecision.cancel;
  }

  Future<void> _showWindowForQuitConfirmation() async {
    final window = ref.read(appWindowControllerProvider);
    try {
      if (!await window.isVisible()) {
        await window.show();
      }
      if (await window.isMinimized()) {
        await window.restore();
      }
      await window.focus();
    } catch (_) {
      // The dialog still tries to open; a hidden window is worse than a
      // failed restore.
    }
  }

  @override
  Widget build(BuildContext context) {
    if (supportsDesktopAppWindowState) {
      final db = ref.watch(aleraDatabaseProvider);
      if (db.hasValue && !_bound) {
        _bound = true;
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (!mounted) {
            return;
          }
          ref
              .read(appWindowLifecycleCoordinatorProvider)
              .bindCloseGate(_closeGate);
        });
      }
    }
    return widget.child;
  }
}
