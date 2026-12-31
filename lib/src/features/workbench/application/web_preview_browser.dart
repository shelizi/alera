import 'package:alera/src/features/workbench/application/web_preview_files.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

/// Where a preview is now.
@immutable
class const WebPreviewPage({
  final Uri? address,

  /// The file of the workspace that is shown, null for a page of the network.
  final String? file,
  final bool loading = false,
  final bool canGoBack = false,
  final bool canGoForward = false,

  /// Why nothing useful is shown, in the words of the system.
  final String? failure,

  /// The system browser ended, so only a new one helps.
  final bool stopped = false,
}) {
  WebPreviewPage copyWith({
    bool? loading,
    bool? canGoBack,
    bool? canGoForward,
    String? failure,
    bool? stopped,
  }) => WebPreviewPage(
    address: address,
    file: file,
    loading: loading ?? this.loading,
    canGoBack: canGoBack ?? this.canGoBack,
    canGoForward: canGoForward ?? this.canGoForward,
    failure: failure ?? this.failure,
    stopped: stopped ?? this.stopped,
  );
}

enum WebPreviewProblem {
  /// Alera has no preview on this system.
  unsupported,

  /// The browser component of the system is not installed.
  componentMissing,
  failed,
}

class const WebPreviewUnavailable(
  final WebPreviewProblem problem, [
  final String? details,
]) implements Exception;

/// One page of the browser that comes with the system. What it shows is not
/// trusted: it has no way to call Alera, and starts no download, window or
/// other program.
abstract interface class WebPreviewBrowser {
  ValueListenable<WebPreviewPage> get page;

  /// Starts it, or throws a [WebPreviewUnavailable].
  ///
  /// [onServed] hears of each file of the workspace the page read, relative to
  /// the workspace.
  Future<void> open({
    required WebPreviewFiles files,
    required ValueChanged<String> onServed,
  });

  /// Shows an HTML file of the workspace.
  Future<void> showFile(String path);
  Future<void> showAddress(Uri address);
  Future<void> goBack();
  Future<void> goForward();
  Future<void> reload();

  /// Frees everything it holds. Safe to call at any time and more than once.
  Future<void> close();

  Widget build(BuildContext context);
}
