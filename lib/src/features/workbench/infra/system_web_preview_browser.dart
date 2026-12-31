import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:alera/src/features/workbench/application/web_preview_browser.dart';
import 'package:alera/src/features/workbench/application/web_preview_files.dart';
import 'package:alera/src/features/workbench/domain/web_preview_target.dart';
import 'package:alera/src/shared/infra/storage/alera_support_directory.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:path/path.dart' as p;
import 'package:webview_all_windows/webview_all_windows.dart';
import 'package:webview_platform_interface/webview_platform_interface.dart';

/// Whether a page may lead to [address]. Everything else would start another
/// program or leave the workspace. Parts of a page may also be made by the page
/// itself.
bool mayWebPreviewOpen(Uri address, {Uri? files, bool mainFrame = true}) {
  if (address.isScheme('http') || address.isScheme('https')) return true;
  if (files != null &&
      address.scheme == files.scheme &&
      address.host == files.host) {
    return true;
  }
  return !mainFrame && const {'about', 'data', 'blob'}.contains(address.scheme);
}

/// WebView2 of Windows and WKWebView of macOS. Both come with the system, and
/// neither shares cookies or sign-ins with the browser of the user.
class SystemWebPreviewBrowser implements WebPreviewBrowser {
  /// Every one that was opened and did not end yet.
  static final _open = <SystemWebPreviewBrowser>{};

  final _page = ValueNotifier(const WebPreviewPage());
  PlatformWebViewController? _controller;
  PlatformWebViewWidget? _view;
  Future<void>? _closing;
  Uri? _base;

  /// The file whose folder decides which hidden files a page may read.
  String _entry = '';

  bool get _closed => _closing != null;

  @override
  ValueListenable<WebPreviewPage> get page => _page;

  @override
  Future<void> open({
    required WebPreviewFiles files,
    required ValueChanged<String> onServed,
  }) async {
    final platform = WebViewPlatform.instance;
    if (platform == null || !(Platform.isWindows || Platform.isMacOS)) {
      throw const WebPreviewUnavailable(.unsupported);
    }
    try {
      if (Platform.isWindows) await _prepareWindows();
      if (_closed) return;
      final controller = platform.createPlatformWebViewController(
        Platform.isWindows
            ? const WindowsWebViewControllerCreationParams()
            : const PlatformWebViewControllerCreationParams(),
      );
      _controller = controller;
      _open.add(this);
      await _configure(platform, controller, files, onServed);
      if (_closed) return;
      _view = platform.createPlatformWebViewWidget(
        PlatformWebViewWidgetCreationParams(controller: controller),
      );
    } on WebPreviewUnavailable {
      rethrow;
    } catch (error) {
      if (_closed) return;
      throw WebPreviewUnavailable(.failed, _words(error));
    }
  }

  /// The browsing data lies in a folder of Alera. The runtime is the one that
  /// is installed; none is shipped.
  static Future<void> _prepareWindows() async {
    if (await WindowsWebViewController.getWebViewVersion() == null) {
      throw const WebPreviewUnavailable(.componentMissing);
    }
    final support = await aleraApplicationSupportDirectory();
    await WindowsWebViewController.ensureEnvironment(
      userDataPath: p.join(support.path, 'web_preview'),
    );
  }

  Future<void> _configure(
    WebViewPlatform platform,
    PlatformWebViewController controller,
    WebPreviewFiles files,
    ValueChanged<String> onServed,
  ) async {
    await controller.prepareSession();
    await controller.setJavaScriptMode(.unrestricted);
    await controller.setOnPlatformPermissionRequest(
      (request) => unawaited(request.deny()),
    );
    await controller.setDownloadDelegate(
      WebViewDownloadDelegate(
        onDownloadRequest: (_) => const WebViewDownloadDecision.cancel(),
      ),
    );
    await controller.setNewWindowDelegate((request) async {
      await request.reject();
      final address = request.url;
      if (_closed || address == null || request.isUserGesture == false) return;
      // A link that asks for a window of its own opens here instead.
      if (mayWebPreviewOpen(address, files: _base)) {
        await controller.loadRequest(LoadRequestParams(uri: address));
      }
    });
    await controller.setOnProcessFailed((failure) {
      // The system renews its helpers itself, and a slow page may go on.
      if (failure.recovery == WebViewProcessRecovery.none) return;
      _update(
        (page) => page.copyWith(
          loading: false,
          stopped: true,
          failure: failure.description ?? failure.kind.name,
        ),
      );
    });
    await controller.setResourceDelegate(
      WebViewResourceDelegate(
        onRequest: (request) => _serve(request, files, onServed),
      ),
    );
    _base = controller.getResourceUri('');

    final navigation = platform.createPlatformNavigationDelegate(
      const PlatformNavigationDelegateCreationParams(),
    );
    // WebView2 drops the body of a form while a delegate decides about it. It
    // needs none: Chromium opens no local file from a page, and asks the user
    // before it starts another program.
    if (!Platform.isWindows) {
      await navigation.setOnNavigationRequest((request) {
        final address = Uri.tryParse(request.url);
        return address != null &&
                mayWebPreviewOpen(
                  address,
                  files: _base,
                  mainFrame: request.isMainFrame,
                )
            ? NavigationDecision.navigate
            : NavigationDecision.prevent;
      });
      // WebView2 shows a page of its own for this.
      await navigation.setOnWebResourceError((error) {
        // Another page was chosen in the meantime, or the page became a
        // download.
        if (error.isForMainFrame != true ||
            const {-999, 102}.contains(error.errorCode)) {
          return;
        }
        _update(
          (page) => page.copyWith(loading: false, failure: error.description),
        );
      });
    }
    await navigation.setOnPageStarted((url) => _moved(url, loading: true));
    await navigation.setOnPageFinished((url) => _moved(url, loading: false));
    await navigation.setOnUrlChange((change) {
      if (change.url case final url?) _moved(url);
    });
    await controller.setPlatformNavigationDelegate(navigation);
  }

  Future<WebViewResourceResponse?> _serve(
    WebViewResourceRequest request,
    WebPreviewFiles files,
    ValueChanged<String> onServed,
  ) async {
    if (_closed || !const {'GET', 'HEAD'}.contains(request.method)) return null;
    final path =
        webPreviewPathParts(request.path.replaceFirst('/', ''))?.join('/') ??
        '';
    final file = await files.resolve(entry: _entry, requested: path);
    if (_closed) return null;
    if (file == null) {
      return WebViewResourceResponse.bytes(
        Uint8List(0),
        mimeType: 'text/plain',
        statusCode: 404,
      );
    }
    onServed(path);
    return WebViewResourceResponse.file(
      file,
      mimeType: webPreviewMimeType(file),
      headers: const {
        'Cache-Control': 'no-store',
        // Pages of the network may neither read these files nor learn the
        // address they are at.
        'Cross-Origin-Resource-Policy': 'same-origin',
        'Referrer-Policy': 'no-referrer',
      },
    );
  }

  void _moved(String url, {bool? loading}) {
    if (_closed) return;
    final address = Uri.tryParse(url);
    final base = _base;
    final local =
        address != null &&
        base != null &&
        address.scheme == base.scheme &&
        address.host == base.host;
    final old = _page.value;
    final same = old.address == address;
    _page.value = WebPreviewPage(
      address: address,
      file: local ? address.pathSegments.join('/') : null,
      loading: loading ?? old.loading,
      canGoBack: old.canGoBack,
      canGoForward: old.canGoForward,
      failure: same && loading != true ? old.failure : null,
    );
    unawaited(_readHistory());
  }

  Future<void> _readHistory() async {
    final controller = _controller;
    if (controller == null) return;
    try {
      final back = await controller.canGoBack();
      final forward = await controller.canGoForward();
      _update((page) => page.copyWith(canGoBack: back, canGoForward: forward));
    } catch (_) {
      // It closed in the meantime.
    }
  }

  void _update(WebPreviewPage Function(WebPreviewPage page) change) {
    if (!_closed) _page.value = change(_page.value);
  }

  static String _words(Object error) =>
      error is PlatformException ? error.message ?? error.code : '$error';

  Future<void> _run(
    Future<void> Function(PlatformWebViewController controller) action,
  ) async {
    final controller = _controller;
    if (_closed || controller == null) return;
    try {
      await action(controller);
    } catch (error) {
      _update((page) => page.copyWith(loading: false, failure: _words(error)));
    }
  }

  @override
  Future<void> showFile(String path) => _run((controller) async {
    _entry = path;
    final address = controller.getResourceUri(path);
    if (address != null) {
      await controller.loadRequest(LoadRequestParams(uri: address));
    }
  });

  @override
  Future<void> showAddress(Uri address) => _run((controller) async {
    if (!mayWebPreviewOpen(address)) return;
    await controller.loadRequest(LoadRequestParams(uri: address));
  });

  @override
  Future<void> goBack() => _run((controller) => controller.goBack());

  @override
  Future<void> goForward() => _run((controller) => controller.goForward());

  @override
  Future<void> reload() => _run((controller) => controller.reload());

  @override
  Future<void> close() => _closing ??= () async {
    final controller = _controller;
    _controller = null;
    _view = null;
    if (controller == null) return;
    // Whoever still shows the page takes it out.
    _page.value = const WebPreviewPage();
    try {
      // The Windows package frees the picture of the page at once, while the
      // thread that draws may still read it. Let the last frame with it pass.
      if (Platform.isWindows) await Future.pause(_lastFrame);
      await controller.closeWebViewSession();
    } catch (_) {
      // What the system could not free ends with Alera.
    } finally {
      _open.remove(this);
    }
  }();

  static const _lastFrame = Duration(milliseconds: 250);

  /// Before the window goes away. The Windows package crashes when the engine
  /// ends while a page is still open.
  static Future<void> closeAll() =>
      Future.wait([for (final browser in _open.toList()) browser.close()]);

  @override
  Widget build(BuildContext context) =>
      _view?.build(context) ?? const SizedBox.shrink();
}
