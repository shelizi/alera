import 'package:alera_web/src/features/version/domain/web_build.dart';
import 'package:alera_web/src/features/version/infra/served_build_time.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'web_update_ports.g.dart';

/// The one served build a reload was already tried for. It has to outlive the
/// reload, also on a page that is signed out.
abstract interface class UpdateAttempts {
  String? get tried;

  /// False when it could not be kept, and then nothing may reload by itself.
  bool keep(String build);
}

class MemoryUpdateAttempts implements UpdateAttempts {
  @override
  String? tried;

  @override
  bool keep(String build) {
    tried = build;
    return true;
  }
}

/// `main` supplies the browser's.
@Riverpod(keepAlive: true)
UpdateAttempts updateAttempts(Ref ref) => MemoryUpdateAttempts();

/// `main` supplies the browser's.
@Riverpod(keepAlive: true)
void Function() pageReload(Ref ref) =>
    throw UnimplementedError('Override pageReloadProvider.');

@Riverpod(keepAlive: true)
WebBuild pageBuild(Ref ref) => WebBuild.current;

@Riverpod(keepAlive: true)
Future<DateTime?> Function() servedBuildReader(Ref ref) => readServedBuildTime;
