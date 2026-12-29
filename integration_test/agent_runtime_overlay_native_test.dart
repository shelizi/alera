import 'dart:io';

import 'package:alera/src/rust/api/agent_runtime_overlay.dart' as native;
import 'package:alera/src/rust/frb_generated.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:integration_test/integration_test.dart';
import 'package:path/path.dart' as p;

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  setUpAll(() async {
    final libraryPath = Platform.environment['ALERA_NATIVE_LIBRARY_PATH'];
    await RustLib.init(
      externalLibrary: libraryPath == null
          ? null
          : ExternalLibrary.open(libraryPath),
    );
  });

  test('clears an overlay through the native bridge', () async {
    final root = await Directory.systemTemp.createTemp('alera-overlay-native-');
    addTearDown(() async {
      if (await root.exists()) {
        await root.delete(recursive: true);
      }
    });

    final overlayRoot = p.join(root.path, 'overlays');
    final overlayPath = p.join(overlayRoot, 'session');
    File(p.join(overlayPath, 'plugins', 'alera.js'))
      ..createSync(recursive: true)
      ..writeAsStringSync('managed-plugin');

    final cleanup = await native.clearAgentRuntimeOverlays(
      targets: <native.AgentRuntimeOverlayCleanupTarget>[
        native.AgentRuntimeOverlayCleanupTarget(
          overlayRoot: overlayRoot,
          overlayPath: overlayPath,
        ),
      ],
    );

    expect(cleanup.removedCount, greaterThan(BigInt.zero));
    expect(Directory(overlayPath).existsSync(), isFalse);
  });

  test('native bridge projects cleanup warnings to Dart', () async {
    final root = await Directory.systemTemp.createTemp(
      'alera-overlay-warning-',
    );
    addTearDown(() async {
      if (await root.exists()) {
        await root.delete(recursive: true);
      }
    });

    final overlayRoot = p.join(root.path, 'overlays');
    final outsidePath = p.join(root.path, 'outside');
    final result = await native.clearAgentRuntimeOverlays(
      targets: <native.AgentRuntimeOverlayCleanupTarget>[
        native.AgentRuntimeOverlayCleanupTarget(
          overlayRoot: overlayRoot,
          overlayPath: outsidePath,
        ),
      ],
    );

    expect(result.removedCount, BigInt.zero);
    expect(result.warnings, isNotEmpty);
    expect(result.warnings.single, contains('strictly contained'));
  });
}
