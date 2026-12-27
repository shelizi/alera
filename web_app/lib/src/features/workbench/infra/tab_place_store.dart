import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:web/web.dart' as web;

/// Session storage, so every browser tab remembers its own place. A remembered
/// session also returns to its place on the next visit.
class TabPlaceStore(final bool Function() _remembered)
    implements WorkbenchPlaceStore {
  static const _key = 'alera.web.place.v1';

  bool _wroteBrowser = false;

  @override
  String? read() =>
      web.window.sessionStorage.getItem(_key) ??
      (_remembered() ? web.window.localStorage.getItem(_key) : null);

  @override
  void write(String? place) {
    _write(web.window.sessionStorage, place);
    final remembered = _remembered();
    if (remembered || _wroteBrowser) {
      _write(web.window.localStorage, remembered ? place : null);
    }
    _wroteBrowser = remembered;
  }

  static void _write(web.Storage storage, String? place) =>
      place == null ? storage.removeItem(_key) : storage.setItem(_key, place);
}
