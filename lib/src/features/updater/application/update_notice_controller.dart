import 'dart:async';

import 'package:alera/src/features/updater/application/update_controller.dart';
import 'package:alera/src/features/updater/domain/alera_update.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'update_notice_controller.g.dart';

enum AleraUpdateNoticePhase {
  ready,

  /// The user asked to install while no checked release was selected.
  preparing,
  downloading,
  applying,
  restarting,
  failed,
}

class const AleraUpdateNotice({
  required final String version,
  required final AleraUpdateNoticePhase phase,
  final double progress = 0,
  final String? failure,
});

/// Owns the notice that offers an update Alera can install by itself.
///
/// It outlives the update state it comes from: the recurring check clears and
/// replaces that state while the notice is still on screen, and a failure of
/// the installation must stay readable until the user acts on it.
@Riverpod(keepAlive: true)
class AleraUpdateNoticeController extends _$AleraUpdateNoticeController {
  String? _announcedVersion;
  String? _version;
  bool _installRequested = false;
  bool _installAfterCheck = false;

  AleraUpdateController get _updates =>
      ref.read(aleraUpdateControllerProvider.notifier);

  @override
  AleraUpdateNotice? build() {
    ref.listen(aleraUpdateControllerProvider, (_, next) => _apply(next));
    return null;
  }

  /// Hides the notice. The same version is not announced again, but a requested
  /// installation goes on and still reports how it ends.
  void dismiss() => state = null;

  /// Shows the notice again after the user explicitly asked for updates.
  ///
  /// Returns false when there is nothing Alera can install by itself.
  bool reveal() {
    final updates = ref.read(aleraUpdateControllerProvider);
    final version = updates.latest?.version.trim() ?? '';
    if (updates.status != .available || version.isEmpty) {
      return false;
    }
    _announce(version);
    return true;
  }

  Future<void> install() async {
    final notice = state;
    if (notice == null || (notice.phase != .ready && notice.phase != .failed)) {
      return;
    }
    _installRequested = true;
    final updates = ref.read(aleraUpdateControllerProvider);
    if (updates.latest != null && !updates.isBusy) {
      await _updates.installLatest();
      return;
    }
    // A recurring check is running or has lost the release, for example
    // offline. Installing now would silently do nothing.
    _installAfterCheck = true;
    _show(.preparing);
    if (!updates.isBusy) {
      await _updates.checkForUpdates();
    }
  }

  void _apply(AleraUpdateState next) {
    switch (next.status) {
      case .available:
        final version = next.latest?.version.trim() ?? '';
        if (version.isEmpty) {
          return;
        }
        if (_installAfterCheck) {
          _installAfterCheck = false;
          _version = _announcedVersion = version;
          if (state != null) {
            _show(.preparing);
          }
          // The controller is still notifying its listeners.
          scheduleMicrotask(() {
            if (ref.mounted) {
              unawaited(_updates.installLatest());
            }
          });
        } else if (version != _announcedVersion) {
          _announce(version);
        }
      case .manualDownloadRequired || .restartRequired:
        _finish();
      case .notAvailable:
        if (_installAfterCheck) {
          _fail(next.message);
        } else if (state?.phase == .ready) {
          _finish();
        }
      case .downloading:
        if (state != null) {
          _show(.downloading, progress: next.progress);
        }
      case .applying:
        if (state != null || _installRequested) {
          _show(.applying);
        }
      case .downloaded:
        if (state != null || _installRequested) {
          _show(.restarting);
        }
      case .error:
        // A failed background check is not news to someone who did not ask.
        final phase = state?.phase;
        if (_installRequested || phase == .downloading || phase == .applying) {
          _fail(next.message);
        }
      case .idle || .checking:
        break;
    }
  }

  void _announce(String version) {
    _version = _announcedVersion = version;
    _installRequested = false;
    _show(.ready);
  }

  void _fail(String? message) {
    _installRequested = false;
    _installAfterCheck = false;
    _show(.failed, failure: message?.trim());
  }

  void _finish() {
    _installRequested = false;
    _installAfterCheck = false;
    state = null;
  }

  void _show(
    AleraUpdateNoticePhase phase, {
    double progress = 0,
    String? failure,
  }) {
    final version = _version;
    if (version == null) {
      return;
    }
    state = AleraUpdateNotice(
      version: version,
      phase: phase,
      progress: progress,
      failure: failure,
    );
  }
}
