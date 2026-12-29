import 'dart:convert';
import 'dart:io';

import 'package:alera/src/rust/api/agent_runtime_overlay.dart' as native;
import 'package:alera/src/shared/infra/storage/alera_support_directory.dart';
import 'package:crypto/crypto.dart';
import 'package:meta/meta.dart';
import 'package:path/path.dart' as p;

typedef AgentOverlayApplicationSupportDirectoryResolver =
    Future<Directory> Function();

typedef AgentRuntimeOverlayNativeCleaner =
    Future<native.AgentRuntimeOverlayCleanupResult> Function({
      required List<native.AgentRuntimeOverlayCleanupTarget> targets,
    });

/// Removes the per-terminal Agent folders that earlier versions wrote.
///
/// The Host prepares Agents at launch now and keeps its own folders.
final class AgentRuntimeOverlayService({
  AgentOverlayApplicationSupportDirectoryResolver? applicationSupportDirectory,
  @visibleForTesting AgentRuntimeOverlayNativeCleaner? nativeCleaner,
}) {
  this
    : _applicationSupportDirectory =
          applicationSupportDirectory ?? aleraApplicationSupportDirectory,
      _nativeCleaner = nativeCleaner ?? native.clearAgentRuntimeOverlays;

  final AgentOverlayApplicationSupportDirectoryResolver
  _applicationSupportDirectory;
  final AgentRuntimeOverlayNativeCleaner _nativeCleaner;

  Future<void> clearTerminalOverlays(String terminalSessionId) async {
    final support = await _applicationSupportDirectory();
    final folder = sha256
        .convert(utf8.encode(terminalSessionId))
        .toString()
        .substring(0, 32);
    final targets = <native.AgentRuntimeOverlayCleanupTarget>[];
    for (final agentKey in const <String>[
      'opencode',
      'pi',
      'copilot',
      'cursor',
      'amp',
      'wrappers',
    ]) {
      final root = p.join(support.path, 'agent-runtime-overlays', agentKey);
      targets.add(
        native.AgentRuntimeOverlayCleanupTarget(
          overlayRoot: root,
          overlayPath: p.join(root, folder),
        ),
      );
    }
    await _nativeCleaner(targets: targets);
  }
}
