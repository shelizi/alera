import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:web/web.dart' as web;

/// Local storage, so every tab and the next visit start with this layout.
class BrowserLayoutStore implements WorkbenchLayoutStore {
  static const _key = 'alera.web.layout.v1';

  @override
  String? read() => web.window.localStorage.getItem(_key);

  @override
  void write(String layout) => web.window.localStorage.setItem(_key, layout);
}
