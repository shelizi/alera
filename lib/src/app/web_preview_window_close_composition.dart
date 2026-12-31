import 'package:alera/src/features/app_window/application/app_window_providers.dart';
import 'package:alera/src/features/workbench/infra/system_web_preview_browser.dart';

/// Ends every web preview before the window goes away, without making the
/// app-window feature depend on the workbench.
webPreviewWindowCloseOverride() {
  return appWindowBeforeDestroyProvider.overrideWithValue(
    SystemWebPreviewBrowser.closeAll,
  );
}
