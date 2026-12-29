import 'dart:io';

import 'package:alera/src/features/agent_status/infra/agent_runtime_overlay_service.dart';
import 'package:alera/src/rust/api/agent_runtime_overlay.dart' as native;
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

void main() {
  test('clears the folders earlier versions wrote for one terminal', () async {
    final support = p.join('alera', 'support');
    final cleaned = <native.AgentRuntimeOverlayCleanupTarget>[];
    final service = AgentRuntimeOverlayService(
      applicationSupportDirectory: () async => Directory(support),
      nativeCleaner: ({required targets}) async {
        cleaned.addAll(targets);
        return native.AgentRuntimeOverlayCleanupResult(
          removedCount: BigInt.zero,
          warnings: const <String>[],
        );
      },
    );

    await service.clearTerminalOverlays('session-5');

    // The first 32 characters of the SHA-256 of the session id, written out
    // because folders that are already on disk have this name.
    const folder = 'd7b2fab495bd092aed57a1cc49972141';
    final overlays = p.join(support, 'agent-runtime-overlays');
    expect(
      <(String, String)>[
        for (final target in cleaned) (target.overlayRoot, target.overlayPath),
      ],
      <(String, String)>[
        for (final agent in const <String>[
          'opencode',
          'pi',
          'copilot',
          'cursor',
          'amp',
          'wrappers',
        ])
          (p.join(overlays, agent), p.join(overlays, agent, folder)),
      ],
    );
  });
}
