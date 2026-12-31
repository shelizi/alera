import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/projects/application/project_providers.dart';
import 'package:alera/src/features/workbench/application/web_preview_browser.dart';
import 'package:alera/src/features/workbench/application/web_preview_file_watch.dart';
import 'package:alera/src/features/workbench/application/web_preview_files.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/application/workbench_providers.dart';
import 'package:alera/src/features/workbench/domain/web_preview_target.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/infra/system_web_preview_browser.dart';
import 'package:alera/src/features/workbench/presentation/web_preview_toolbar.dart';
import 'package:alera/src/features/workbench/presentation/workbench_cover_scope.dart';
import 'package:alera/src/shared/infra/uri/uri_providers.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The content of a `webPreview` tab. The browser lives only while the tab can
/// be seen; what is kept in between is the last address.
class const WorkspaceWebPreviewSurface({
  super.key,
  required final Workspace workspace,
  required final WorkspaceTabRecord tab,
  required final ValueChanged<String> onOpenEditorTab,
  final WebPreviewBrowser Function() createBrowser =
      SystemWebPreviewBrowser.new,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceWebPreviewSurface> createState() =>
      _WorkspaceWebPreviewSurfaceState();
}

class _WorkspaceWebPreviewSurfaceState
    extends ConsumerState<WorkspaceWebPreviewSurface> {
  final _address = TextEditingController();
  final _addressFocus = FocusNode();
  late WebPreviewFiles _files;
  WebPreviewBrowser? _browser;
  WebPreviewFileWatch? _watch;
  WebPreviewUnavailable? _unavailable;

  /// What is shown now, which following a link does not store in the tab.
  WebPreviewTarget? _shown;
  bool _ready = false;
  bool _missing = false;
  bool _covered = false;
  bool _begun = false;

  Object get _storageId => ValueKey(('web-preview', widget.tab.id));

  @override
  void initState() {
    super.initState();
    _files = WebPreviewFiles(workspacePath: widget.workspace.path);
    _addressFocus.addListener(_showAddress);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final first = !_begun;
    _begun = true;
    if (first) _shown = _remembered() ?? widget.tab.webPreviewTarget;
    final covered = WorkbenchCoverScope.coveredOf(context);
    if (!first && covered == _covered) return;
    _covered = covered;
    covered ? _stop() : _start();
  }

  @override
  void didUpdateWidget(WorkspaceWebPreviewSurface old) {
    super.didUpdateWidget(old);
    final target = widget.tab.webPreviewTarget;
    final moved = old.workspace.path != widget.workspace.path;
    if (moved) {
      _files = WebPreviewFiles(workspacePath: widget.workspace.path);
    }
    if (moved || target != old.tab.webPreviewTarget) {
      _shown = target;
      if (_covered) return;
      _browser == null || moved ? _start() : unawaited(_show());
    }
  }

  @override
  void dispose() {
    _stop();
    _addressFocus.dispose();
    _address.dispose();
    super.dispose();
  }

  WebPreviewTarget? _remembered() {
    final stored = PageStorage.maybeOf(context)
        ?.readState(context, identifier: _storageId);
    return stored is (WebPreviewTarget?, WebPreviewTarget) &&
            stored.$1 == widget.tab.webPreviewTarget
        ? stored.$2
        : null;
  }

  void _start() {
    _stop();
    _unavailable = null;
    _missing = false;
    _showAddress();
    if (_shown == null) return;
    final browser = _browser = widget.createBrowser();
    final watch = _watch = WebPreviewFileWatch(
      files: ref.read(workspaceFileServiceProvider),
      workspacePath: widget.workspace.path,
      onChanged: _filesChanged,
    );
    browser.page.addListener(_pageChanged);
    unawaited(_open(browser, watch));
  }

  Future<void> _open(
    WebPreviewBrowser browser,
    WebPreviewFileWatch watch,
  ) async {
    try {
      await browser.open(files: _files, onServed: watch.add);
      if (!mounted || _browser != browser) return;
      setState(() => _ready = true);
      await _show();
    } on WebPreviewUnavailable catch (error) {
      if (mounted && _browser == browser) setState(() => _unavailable = error);
    }
  }

  void _stop() {
    final browser = _browser;
    final watch = _watch;
    _browser = null;
    _watch = null;
    _ready = false;
    browser?.page.removeListener(_pageChanged);
    if (browser != null) unawaited(browser.close());
    if (watch != null) unawaited(watch.close());
  }

  /// Loads what [_shown] names.
  Future<void> _show() async {
    final browser = _browser;
    final target = _shown;
    _showAddress();
    if (browser == null || !_ready) return;
    switch (target) {
      case null:
        break;
      case WebPreviewUrl():
        if (_missing) setState(() => _missing = false);
        await browser.showAddress(target.uri);
      case WebPreviewFile():
        _watch?.add(target.path);
        final found = await _files.resolve(
          entry: target.path,
          requested: target.path,
        );
        if (!mounted || _browser != browser || _shown != target) return;
        setState(() => _missing = found == null);
        if (found != null) await browser.showFile(target.path);
    }
  }

  /// A page of the network does not depend on the file, and loading it again
  /// would lose what was typed there.
  void _filesChanged() {
    final browser = _browser;
    if (!mounted || browser == null) return;
    final page = browser.page.value;
    if (_missing) {
      unawaited(_show());
    } else if (page.file != null || page.address == null) {
      unawaited(browser.reload());
    }
  }

  void _pageChanged() {
    final page = _browser?.page.value;
    if (!mounted || page == null) return;
    final now = switch (page) {
      WebPreviewPage(:final file?) => WebPreviewTarget.file(file),
      WebPreviewPage(:final address?) => WebPreviewTarget.url('$address'),
      _ => null,
    };
    if (now != null && now != _shown) {
      _shown = now;
      PageStorage.maybeOf(context)?.writeState(context, (
        widget.tab.webPreviewTarget,
        now,
      ), identifier: _storageId);
    }
    _showAddress();
    setState(() {});
  }

  /// Never under the hands of somebody who types.
  void _showAddress() {
    if (_addressFocus.hasFocus) return;
    final text = switch (_shown) {
      WebPreviewFile(:final path) => path,
      WebPreviewUrl(:final value) => value,
      null => '',
    };
    if (_address.text != text) _address.text = text;
  }

  Future<void> _goTo(String text) async {
    final file = WebPreviewTarget.file(text.trim());
    final target =
        file != null &&
            await _files.resolve(entry: file.path, requested: file.path) != null
        ? file
        : WebPreviewTarget.typed(text);
    if (!mounted) return;
    if (target == null) {
      _say('Enter a web address or an HTML file of this workspace.');
      return;
    }
    _addressFocus.unfocus();
    if (target == widget.tab.webPreviewTarget) {
      _shown = target;
      _browser == null ? _start() : unawaited(_show());
      return;
    }
    try {
      await ref
          .read(workbenchControllerProvider.notifier)
          .retargetWebPreviewTab(tabId: widget.tab.id, target: target);
    } catch (_) {
      _say('Could not change the address of this tab.');
    }
  }

  Future<void> _openOutside() async {
    var opened = false;
    try {
      switch (_shown) {
        case null:
          return;
        case WebPreviewUrl(:final uri):
          await ref.read(externalUriLauncherProvider).open(uri);
          opened = true;
        case WebPreviewFile(:final path):
          final file = await _files.resolve(entry: path, requested: path);
          if (!mounted) return;
          if (file == null) {
            _say('Not opened, because this is no HTML file of this workspace.');
            return;
          }
          opened =
              (await ref
                      .read(workspaceFolderOpenerProvider)
                      .openWithDefaultApplication(file))
                  .ok;
      }
    } catch (_) {
      // Said below.
    }
    if (!opened) _say('Could not open the default browser.');
  }

  void _say(String message) {
    if (!mounted) return;
    AleraToast.show(context, message: context.tr(message), tone: .error);
  }

  @override
  Widget build(BuildContext context) {
    final browser = _browser;
    final page = browser?.page.value ?? const WebPreviewPage();
    final shown = _shown;
    final live = _ready && browser != null;
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        WebPreviewToolbar(
          address: _address,
          addressFocus: _addressFocus,
          onAddress: (text) => unawaited(_goTo(text)),
          loading: page.loading,
          onBack: live && page.canGoBack
              ? () => unawaited(browser.goBack())
              : null,
          onForward: live && page.canGoForward
              ? () => unawaited(browser.goForward())
              : null,
          onReload: shown == null ? null : _reload,
          onOpenSource: shown is WebPreviewFile
              ? () => widget.onOpenEditorTab(shown.path)
              : null,
          onOpenInBrowser: shown == null
              ? null
              : () => unawaited(_openOutside()),
        ),
        const Divider(height: 1),
        Expanded(child: _content(context, page)),
      ],
    );
  }

  void _reload() {
    final browser = _browser;
    if (browser == null || !_ready || browser.page.value.stopped) {
      setState(_start);
    } else if (_missing || browser.page.value.failure != null) {
      unawaited(_show());
    } else {
      unawaited(browser.reload());
    }
  }

  Widget _content(BuildContext context, WebPreviewPage page) {
    if (_shown == null) {
      return const AleraEmptyState(
        icon: AleraIcons.public,
        message:
            'This tab names nothing Alera can show. Enter another address.',
      );
    }
    if (_unavailable case final problem?) {
      return _Notice(
        title: 'Preview Unavailable',
        message: switch (problem.problem) {
          .unsupported => 'Alera cannot show web pages inside a tab on this system. Open the page in your default browser instead.',
          .componentMissing => 'The Microsoft Edge WebView2 Runtime is not installed on this computer. Install it from Microsoft, or open the page in your default browser.',
          .failed => 'The browser component of the system could not start. Open the page in your default browser instead.',
        },
        details: problem.details,
        onOpen: () => unawaited(_openOutside()),
      );
    }
    if (_missing) {
      return const AleraEmptyState(
        icon: AleraIcons.public,
        message: 'This workspace has no such HTML file.',
      );
    }
    final browser = _browser;
    if (!_ready || browser == null) return const SizedBox.expand();
    if (page.failure case final failure?) {
      return _Notice(
        title: page.stopped ? 'The Page Stopped' : 'Page Not Loaded',
        message: 'Reload it, or open it in your default browser.',
        details: failure,
        onOpen: () => unawaited(_openOutside()),
      );
    }
    // The view of macOS takes clicks meant for a dialog above it, so it leaves
    // while one is open. The page goes on.
    if (defaultTargetPlatform == TargetPlatform.macOS &&
        ModalRoute.isCurrentOf(context) == false) {
      return const SizedBox.expand();
    }
    return ClipRect(child: browser.build(context));
  }
}

class const _Notice({
  required final String title,
  required final String message,
  final String? details,
  required final VoidCallback onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => AleraEmptyState(
    icon: AleraIcons.public,
    title: title,
    message: [
      context.tr(message),
      if (details case final details? when details.isNotEmpty) details,
    ].join('\n\n'),
    action: FilledButton(
      onPressed: onOpen,
      child: Text(context.tr('Open in Default Browser')),
    ),
  );
}
