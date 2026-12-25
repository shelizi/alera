import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:web/web.dart' as web;

/// Session storage, so every browser tab remembers its own place.
class TabPlaceStore implements WorkbenchPlaceStore {
  static const _key = 'alera.web.place.v1';

  @override
  String? read() => web.window.sessionStorage.getItem(_key);

  @override
  void write(String? place) => place == null
      ? web.window.sessionStorage.removeItem(_key)
      : web.window.sessionStorage.setItem(_key, place);
}
