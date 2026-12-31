import 'dart:async';

import 'package:alera/src/app/providers.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/forms/alera_text_field.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/icons/alera_file_icon.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/layout/alera_dialog.dart';
import 'package:alera/src/design_system/typography/alera_search_highlighted_text.dart';
import 'package:alera/src/design_system/menus/alera_text_selection_toolbar.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/application/mcp_preview_snapshot.dart';
import 'package:alera/src/features/workbench/infra/markdown_clipboard_image_loader.dart';
import 'package:alera/src/features/workbench/infra/markdown_rich_clipboard.dart';
import 'package:alera/src/features/workbench/infra/markdown_rich_clipboard_media.dart';
import 'package:alera/src/features/workbench/domain/web_preview_target.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/presentation/web_preview_launchers.dart';
import 'package:alera/src/features/workbench/presentation/workspace_editor_surface.dart';
import 'package:alera/src/features/workbench/presentation/workspace_markdown_uri_policy.dart';
import 'package:alera/src/features/workbench/presentation/workspace_markdown_viewer_images.dart';
import 'package:alera/src/features/workbench/presentation/workspace_merman_viewer_surface.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter/services.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:gpt_markdown/gpt_markdown.dart';
import 'package:path/path.dart' as p;

@visibleForTesting
const Duration workspaceMarkdownViewerEditorUpdateDebounce = Duration(
  milliseconds: 75,
);

class const WorkspaceMarkdownViewerSurface({
  super.key,
  required final Workspace workspace,
  required final WorkspaceTabRecord tab,
  required final ValueChanged<String> onOpenEditorTab,
  final void Function(String relativePath, String? fragment)?
  onOpenMarkdownReference,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceMarkdownViewerSurface> createState() =>
      _WorkspaceMarkdownViewerSurfaceState();
}

class _WorkspaceMarkdownViewerSurfaceState
    extends ConsumerState<WorkspaceMarkdownViewerSurface> {
  late final WorkspaceFileService _workspaceFiles;
  late final EditorSessionRegistry _editorSessions;
  late final McpPreviewRegistry _mcpPreviewRegistry;
  String? _content;
  Object? _loadError;
  bool _loading = true;
  bool _usingDirtyEditorContent = false;
  int _loadRequestId = 0;
  Listenable? _editorDocumentChanges;
  Timer? _editorUpdateDebounceTimer;
  late final ScrollController _verticalScrollController;
  late final TextEditingController _searchController;
  late final FocusNode _searchFocusNode;
  late final FocusNode _surfaceFocusNode;
  final GlobalKey _markdownContentKey = GlobalKey(
    debugLabel: 'markdown-viewer-content',
  );
  bool _searchOpen = false;
  int _searchMatchCount = 0;
  int _searchMatchIndex = -1;

  @override
  void initState() {
    super.initState();
    _workspaceFiles = ref.read(workspaceFileServiceProvider);
    _editorSessions = ref.read(editorSessionRegistryProvider);
    _mcpPreviewRegistry = ref.read(mcpPreviewRegistryProvider);
    _mcpPreviewRegistry.register(
      widget.workspace,
      widget.tab,
      this,
      _mcpSnapshot,
    );
    _verticalScrollController = ScrollController();
    _searchController = TextEditingController();
    _searchFocusNode = FocusNode(debugLabel: 'MarkdownPreviewSearch');
    _surfaceFocusNode = FocusNode(debugLabel: 'MarkdownPreview');
    _subscribeToEditorDocument();
    unawaited(_load());
  }

  @override
  void didUpdateWidget(covariant WorkspaceMarkdownViewerSurface oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.workspace.id != widget.workspace.id ||
        oldWidget.workspace.path != widget.workspace.path ||
        oldWidget.tab.id != widget.tab.id ||
        oldWidget.tab.workspaceId != widget.tab.workspaceId ||
        oldWidget.tab.kind != widget.tab.kind ||
        oldWidget.tab.filePath != widget.tab.filePath) {
      _mcpPreviewRegistry.unregister(oldWidget.workspace, oldWidget.tab, this);
      // Invalidate any outstanding read before rebinding, including to a
      // missing file. Never expose the old path's content under the new Tab.
      _loadRequestId += 1;
      _content = null;
      _loading = true;
      _loadError = null;
      _usingDirtyEditorContent = false;
      _mcpPreviewRegistry.register(
        widget.workspace,
        widget.tab,
        this,
        _mcpSnapshot,
      );
      _searchController.clear();
      _searchOpen = false;
      _searchMatchCount = 0;
      _searchMatchIndex = -1;
      _subscribeToEditorDocument();
      unawaited(_load());
    } else if (oldWidget.tab.markdownFragment != widget.tab.markdownFragment) {
      _scheduleFragmentReveal();
    }
  }

  @override
  void dispose() {
    _mcpPreviewRegistry.unregister(widget.workspace, widget.tab, this);
    _loadRequestId += 1;
    _editorUpdateDebounceTimer?.cancel();
    _editorDocumentChanges?.removeListener(_handleEditorSessionChanged);
    _verticalScrollController.dispose();
    _searchController.dispose();
    _searchFocusNode.dispose();
    _surfaceFocusNode.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final filePath = widget.tab.filePath;
    if (filePath == null) {
      return const _MarkdownViewerMessage(
        message: 'This markdown viewer tab has no file.',
      );
    }

    Widget content;
    // Keep the already-rendered document mounted during background reloads.
    // Replacing it with a spinner discards its active text selection, so a
    // filesystem watcher event can make a single-line copy unexpectedly fail.
    if (_loading && _content == null) {
      content = const Center(child: CircularProgressIndicator());
    } else if (_loadError case final loadError?) {
      content = _MarkdownViewerMessage(message: _messageFor(loadError));
    } else {
      content = ScrollbarTheme(
        data: Theme.of(context).scrollbarTheme.copyWith(
          thumbVisibility: WidgetStateProperty.all(true),
          trackVisibility: WidgetStateProperty.all(true),
          thickness: WidgetStateProperty.all(8),
          thumbColor: WidgetStateProperty.all(AleraTokens.foregroundMuted),
          trackColor: WidgetStateProperty.all(AleraTokens.surfaceElevated),
          trackBorderColor: WidgetStateProperty.all(AleraTokens.borderSubtle),
          radius: const Radius.circular(4),
        ),
        child: SelectionArea(
          contextMenuBuilder: (menuContext, region) =>
              AleraTextSelectionToolbar(
                anchors: region.contextMenuAnchors,
                buttonItems: <ContextMenuButtonItem>[
                  ...region.contextMenuButtonItems,
                  ContextMenuButtonItem(
                    label: 'Copy document with formatting',
                    onPressed: () => unawaited(_copyFormattedDocument()),
                  ),
                ],
              ),
          child: Scrollbar(
            controller: _verticalScrollController,
            thumbVisibility: true,
            notificationPredicate: (notification) =>
                notification.metrics.axis == Axis.vertical,
            child: SingleChildScrollView(
              key: PageStorageKey<String>(
                'markdown-viewer-scroll:${widget.workspace.id}:${widget.tab.id}:$filePath',
              ),
              controller: _verticalScrollController,
              padding: const EdgeInsets.all(AleraTokens.space24),
              child: KeyedSubtree(
                key: _markdownContentKey,
                child: GptMarkdownTheme(
                  gptThemeData: GptMarkdownThemeData(
                    brightness: .dark,
                    linkColor: AleraTokens.info,
                    highlightColor: AleraTokens.accentSubtle,
                  ),
                  child: DefaultTextStyle(
                    style:
                        Theme.of(context).textTheme.bodyMedium?.copyWith(
                          color: AleraTokens.foreground,
                          height: 1.45,
                        ) ??
                        const TextStyle(
                          color: AleraTokens.foreground,
                          height: 1.45,
                        ),
                    child: GptMarkdown(
                      _content ?? '',
                      styleSheet: const GptMarkdownStyleSheet(
                        latex: LatexStyle(scrollBlockHorizontally: true),
                      ),
                      inlinePatterns: _markdownSearchPatterns(),
                      tableBuilder: (context, rows, textStyle, config) =>
                          _MarkdownViewerTable(
                            rows: rows,
                            textStyle: textStyle,
                            config: config,
                            searchPatterns: _markdownSearchPatterns(),
                            workspacePath: widget.workspace.path,
                            markdownPath: filePath,
                          ),
                      codeBuilder: (context, name, code, closed) =>
                          isMarkdownMermaidFence(name)
                          ? _MarkdownViewerMermaidBlock(
                              workspaceFiles: _workspaceFiles,
                              source: code,
                              diagramId:
                                  '${widget.tab.filePath ?? 'markdown-preview'}:${code.hashCode.toUnsigned(32)}',
                            )
                          : _MarkdownViewerCodeBlock(
                              language: name,
                              code: code,
                              searchQuery: _searchOpen
                                  ? _searchController.text
                                  : '',
                            ),
                      imageBuilder: _buildImage,
                      onLinkTap: (url, _) => unawaited(_openLink(url)),
                      linkBuilder: _buildLink,
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
    }

    final platform = Theme.of(context).platform;
    final useMeta = platform == TargetPlatform.macOS;
    return CallbackShortcuts(
      bindings: <ShortcutActivator, VoidCallback>{
        SingleActivator(
          LogicalKeyboardKey.keyF,
          control: !useMeta,
          meta: useMeta,
        ): _openSearch,
        SingleActivator(
          LogicalKeyboardKey.keyC,
          shift: true,
          control: !useMeta,
          meta: useMeta,
        ): () =>
            unawaited(_copyFormattedDocument()),
      },
      child: Focus(
        focusNode: _surfaceFocusNode,
        autofocus: true,
        child: DecoratedBox(
          decoration: const BoxDecoration(color: AleraTokens.bg),
          child: Column(
            crossAxisAlignment: .stretch,
            children: <Widget>[
              _MarkdownViewerFileBar(
                path: workspaceEditorDisplayPath(
                  workspace: widget.workspace,
                  filePath: filePath,
                ),
                loading: _loading,
                searchOpen: _searchOpen,
                onSearch: _openSearch,
                onRefresh: () => unawaited(_load()),
                onCopyFormatted: _content == null || _loadError != null
                    ? null
                    : () => unawaited(_copyFormattedDocument()),
                onOpenEditor: () => widget.onOpenEditorTab(filePath),
              ),
              if (_searchOpen)
                _MarkdownViewerSearchBar(
                  controller: _searchController,
                  focusNode: _searchFocusNode,
                  matchCount: _searchMatchCount,
                  matchIndex: _searchMatchIndex,
                  onChanged: _updateSearch,
                  onPrevious: _previousSearchMatch,
                  onNext: _nextSearchMatch,
                  onClose: _closeSearch,
                ),
              const Divider(height: 1, color: AleraTokens.borderSubtle),
              Expanded(child: content),
            ],
          ),
        ),
      ),
    );
  }

  List<InlinePattern>? _markdownSearchPatterns() {
    if (!_searchOpen) {
      return null;
    }
    final query = _searchController.text.trim();
    if (query.isEmpty) {
      return null;
    }
    return <InlinePattern>[
      InlinePattern(
        pattern: RegExp(
          RegExp.escape(query),
          caseSensitive: false,
          multiLine: true,
        ),
        scopes: MarkdownComponent.allScopes,
        builder: (context, match, style) =>
            TextSpan(text: match.group(0), style: aleraSearchMatchStyle(style)),
      ),
    ];
  }

  void _openSearch() {
    if (!_searchOpen) {
      setState(() => _searchOpen = true);
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) {
        return;
      }
      _searchFocusNode.requestFocus();
      _searchController.selection = TextSelection(
        baseOffset: 0,
        extentOffset: _searchController.text.length,
      );
    });
  }

  void _closeSearch() {
    if (!_searchOpen) {
      return;
    }
    setState(() => _searchOpen = false);
    _surfaceFocusNode.requestFocus();
  }

  void _updateSearch(String query) {
    final offsets = markdownViewerSearchMatchOffsets(_content ?? '', query);
    setState(() {
      _searchMatchCount = offsets.length;
      _searchMatchIndex = offsets.isEmpty ? -1 : 0;
    });
    _revealSearchMatch(offsets);
  }

  void _previousSearchMatch() => _moveSearchMatch(-1);

  void _nextSearchMatch() => _moveSearchMatch(1);

  void _moveSearchMatch(int delta) {
    final offsets = markdownViewerSearchMatchOffsets(
      _content ?? '',
      _searchController.text,
    );
    if (offsets.isEmpty) {
      return;
    }
    setState(() {
      final current = _searchMatchIndex < 0 ? 0 : _searchMatchIndex;
      _searchMatchIndex = (current + delta) % offsets.length;
      if (_searchMatchIndex < 0) {
        _searchMatchIndex += offsets.length;
      }
      _searchMatchCount = offsets.length;
    });
    _revealSearchMatch(offsets);
  }

  void _refreshSearchForContentChange() {
    _scheduleFragmentReveal();
    if (!_searchOpen || _searchController.text.isEmpty) {
      return;
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        _updateSearch(_searchController.text);
      }
    });
  }

  void _revealSearchMatch([List<int>? offsets]) {
    if (!_verticalScrollController.hasClients || _searchMatchIndex < 0) {
      return;
    }
    final matches =
        offsets ??
        markdownViewerSearchMatchOffsets(
          _content ?? '',
          _searchController.text,
        );
    if (_searchMatchIndex >= matches.length || matches.isEmpty) {
      return;
    }
    final contentLength = (_content ?? '').length;
    if (contentLength == 0) {
      return;
    }
    final ratio = (matches[_searchMatchIndex] / contentLength).clamp(0.0, 1.0);
    final target = _verticalScrollController.position.maxScrollExtent * ratio;
    unawaited(
      _verticalScrollController.animateTo(
        target,
        duration: const Duration(milliseconds: 160),
        curve: Curves.easeOut,
      ),
    );
  }

  /// Return the loaded Markdown source that the preview actually renders,
  /// not another read of the file or a newer, not-yet-rendered editor buffer.
  McpPreviewSnapshot? _mcpSnapshot() {
    final text = _content;
    if (!mounted ||
        widget.tab.kind != WorkspaceTabKind.markdownViewer ||
        widget.tab.filePath == null ||
        _loading ||
        _loadError != null ||
        _editorUpdateDebounceTimer != null ||
        text == null) {
      return null;
    }
    return (text: text, dirty: _usingDirtyEditorContent);
  }

  Future<void> _load() async {
    final filePath = widget.tab.filePath;
    if (filePath == null) {
      return;
    }
    final dirtyEditorContent = _dirtyEditorContentForCurrentFile();
    if (dirtyEditorContent != null) {
      if (!shouldUpdateMarkdownViewerDirtyContent(
        currentContent: _content,
        dirtyEditorContent: dirtyEditorContent,
        loading: _loading,
        loadError: _loadError,
        usingDirtyEditorContent: _usingDirtyEditorContent,
      )) {
        return;
      }
      _loadRequestId += 1;
      setState(() {
        _content = dirtyEditorContent;
        _loadError = null;
        _loading = false;
        _usingDirtyEditorContent = true;
      });
      _refreshSearchForContentChange();
      return;
    }
    final requestId = ++_loadRequestId;
    setState(() {
      _loading = true;
      _loadError = null;
      _usingDirtyEditorContent = false;
    });
    try {
      final file = await _workspaceFiles.readTextFile(
        workspacePath: widget.workspace.path,
        relativePath: filePath,
      );
      if (!mounted || requestId != _loadRequestId) {
        return;
      }
      final latestDirtyEditorContent = _dirtyEditorContentForCurrentFile();
      setState(() {
        _content = latestDirtyEditorContent ?? file.content;
        _loadError = null;
        _loading = false;
        _usingDirtyEditorContent = latestDirtyEditorContent != null;
      });
      _refreshSearchForContentChange();
    } catch (error) {
      if (!mounted || requestId != _loadRequestId) {
        return;
      }
      final latestDirtyEditorContent = _dirtyEditorContentForCurrentFile();
      setState(() {
        _content = latestDirtyEditorContent;
        _loadError = latestDirtyEditorContent == null ? error : null;
        _loading = false;
        _usingDirtyEditorContent = latestDirtyEditorContent != null;
      });
      _refreshSearchForContentChange();
    }
  }

  void _handleEditorSessionChanged() {
    if (!mounted) {
      return;
    }
    _editorUpdateDebounceTimer?.cancel();
    _editorUpdateDebounceTimer = Timer(
      workspaceMarkdownViewerEditorUpdateDebounce,
      () {
        _editorUpdateDebounceTimer = null;
        if (mounted) {
          _applyEditorSessionChange();
        }
      },
    );
  }

  void _applyEditorSessionChange() {
    final dirtyEditorContent = _dirtyEditorContentForCurrentFile();
    if (dirtyEditorContent != null) {
      _loadRequestId += 1;
      setState(() {
        _content = dirtyEditorContent;
        _loadError = null;
        _loading = false;
        _usingDirtyEditorContent = true;
      });
      _refreshSearchForContentChange();
      return;
    }
    unawaited(_load());
  }

  void _subscribeToEditorDocument() {
    _editorDocumentChanges?.removeListener(_handleEditorSessionChanged);
    _editorUpdateDebounceTimer?.cancel();
    _editorUpdateDebounceTimer = null;
    final filePath = widget.tab.filePath;
    if (filePath == null) {
      _editorDocumentChanges = null;
      return;
    }
    _editorDocumentChanges = _editorSessions.documentChangesForPath(
      workspacePath: widget.workspace.path,
      relativePath: filePath,
    )..addListener(_handleEditorSessionChanged);
  }

  String? _dirtyEditorContentForCurrentFile() {
    final filePath = widget.tab.filePath;
    if (filePath == null) {
      return null;
    }
    return _editorSessions.dirtyTextForPath(
      workspacePath: widget.workspace.path,
      relativePath: filePath,
    );
  }

  Widget _buildImage(
    BuildContext context,
    String imageUrl,
    double? width,
    double? height,
  ) {
    return _MarkdownViewerCopyableImage(
      workspacePath: widget.workspace.path,
      markdownPath: widget.tab.filePath,
      imageUrl: imageUrl,
      width: width,
      height: height,
    );
  }

  /// The package handles the click. A second button lets the user choose where
  /// a web page opens.
  Widget _buildLink(
    BuildContext context,
    InlineSpan label,
    String url,
    TextStyle style,
  ) => MouseRegion(
    cursor: SystemMouseCursors.click,
    child: GestureDetector(
      onSecondaryTapUp: WebPreviewTarget.url(url) == null
          ? null
          : (details) => unawaited(
              showWebLinkMenu(
                this.context,
                position: details.globalPosition,
                link: url,
                workspace: widget.workspace,
              ),
            ),
      // The paragraph around it scales already.
      child: Text.rich(label, textScaler: TextScaler.noScaling),
    ),
  );

  Future<void> _openLink(String rawUrl) async {
    final currentPath = widget.tab.filePath;
    final reference = currentPath == null
        ? null
        : resolveMarkdownViewerReference(
            currentMarkdownPath: currentPath,
            rawUrl: rawUrl,
          );
    if (reference != null) {
      final keyboard = HardwareKeyboard.instance;
      if (keyboard.isControlPressed || keyboard.isMetaPressed) {
        final navigate = widget.onOpenMarkdownReference;
        if (navigate == null) {
          await _showMarkdownReference(reference);
        } else {
          navigate(reference.path, reference.fragment);
        }
      } else {
        await _showMarkdownReference(reference);
      }
      return;
    }
    final uri = Uri.tryParse(rawUrl);
    if (!isSupportedMarkdownViewerLinkUri(uri)) {
      _showToast('Link cannot be opened', tone: .error);
      return;
    }
    try {
      await ref.read(externalUriLauncherProvider).open(uri!);
    } catch (_) {
      _showToast('Link cannot be opened', tone: .error);
    }
  }

  Future<void> _showMarkdownReference(MarkdownViewerReference reference) async {
    try {
      final currentPath = widget.tab.filePath;
      final content = reference.path == currentPath && _content != null
          ? _content!
          : (await _workspaceFiles.readTextFile(
              workspacePath: widget.workspace.path,
              relativePath: reference.path,
            )).content;
      final section = markdownViewerReferenceSection(
        content,
        reference.fragment,
      );
      if (section == null) {
        _showToast('Referenced section was not found', tone: .error);
        return;
      }
      if (!mounted) return;
      await showDialog<void>(
        context: context,
        builder: (dialogContext) => AleraDialog(
          maxWidth: 820,
          maxHeight: 720,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              Padding(
                padding: const EdgeInsets.fromLTRB(
                  AleraTokens.space20,
                  AleraTokens.space16,
                  AleraTokens.space8,
                  AleraTokens.space8,
                ),
                child: Row(
                  children: <Widget>[
                    Expanded(
                      child: Text(
                        reference.fragment == null
                            ? reference.path
                            : '${reference.path}#${reference.fragment}',
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    AleraIconButton(
                      tooltip: 'Close',
                      icon: AleraIcons.close,
                      onPressed: () => Navigator.of(dialogContext).pop(),
                    ),
                  ],
                ),
              ),
              const Divider(height: 1, color: AleraTokens.borderSubtle),
              Flexible(
                child: SingleChildScrollView(
                  padding: const EdgeInsets.all(AleraTokens.space20),
                  child: SelectionArea(
                    contextMenuBuilder:
                        AleraTextSelectionToolbar.selectableRegion,
                    child: GptMarkdownTheme(
                      gptThemeData: GptMarkdownThemeData(
                        brightness: .dark,
                        linkColor: AleraTokens.info,
                        highlightColor: AleraTokens.accentSubtle,
                      ),
                      child: GptMarkdown(
                        section,
                        styleSheet: const GptMarkdownStyleSheet(
                          latex: LatexStyle(scrollBlockHorizontally: true),
                        ),
                        tableBuilder: (context, rows, textStyle, config) =>
                            _MarkdownViewerTable(
                              rows: rows,
                              textStyle: textStyle,
                              config: config,
                              searchPatterns: null,
                              workspacePath: widget.workspace.path,
                              markdownPath: reference.path,
                            ),
                        codeBuilder: (context, name, code, closed) =>
                            isMarkdownMermaidFence(name)
                            ? _MarkdownViewerMermaidBlock(
                                workspaceFiles: _workspaceFiles,
                                source: code,
                                diagramId:
                                    '${reference.path}:${code.hashCode.toUnsigned(32)}',
                              )
                            : _MarkdownViewerCodeBlock(
                                language: name,
                                code: code,
                                searchQuery: '',
                              ),
                        imageBuilder: (context, imageUrl, width, height) =>
                            _MarkdownViewerCopyableImage(
                              workspacePath: widget.workspace.path,
                              markdownPath: reference.path,
                              imageUrl: imageUrl,
                              width: width,
                              height: height,
                            ),
                      ),
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      );
    } catch (_) {
      _showToast('Referenced content cannot be opened', tone: .error);
    }
  }

  void _scheduleFragmentReveal() {
    final fragment = widget.tab.markdownFragment;
    final content = _content;
    if (fragment == null || content == null || content.isEmpty) return;
    final offset = markdownViewerReferenceOffset(content, fragment);
    if (offset == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_verticalScrollController.hasClients) return;
      final ratio = (offset / content.length).clamp(0.0, 1.0);
      final target = _verticalScrollController.position.maxScrollExtent * ratio;
      unawaited(
        _verticalScrollController.animateTo(
          target,
          duration: const Duration(milliseconds: 180),
          curve: Curves.easeOut,
        ),
      );
    });
  }

  Future<void> _copyFormattedDocument() async {
    final content = _content;
    if (content == null) return;
    try {
      final filePath = widget.tab.filePath;
      if (filePath == null) return;
      final resolver = MarkdownClipboardImageLoader(
        workspacePath: widget.workspace.path,
        markdownPath: filePath,
      );
      final data = await markdownRichClipboardDocumentWithMedia(
        markdown: content,
        imageResolver: resolver.load,
        diagramIdPrefix: filePath,
        diagramRenderer: (source, diagramId) async {
          final svg = await _workspaceFiles.renderMermanSource(
            source: source,
            diagramId: diagramId,
          );
          return markdownClipboardRasterizeSvg(svg);
        },
      );
      final rich = await const MarkdownRichClipboard().copy(data);
      _showToast(rich ? 'Copied with formatting' : 'Copied as plain text');
    } catch (_) {
      _showToast('Cannot copy Markdown preview', tone: .error);
    }
  }

  void _showToast(String message, {AleraToastTone tone = AleraToastTone.info}) {
    if (!mounted) {
      return;
    }
    AleraToast.show(context, message: message, tone: tone);
  }

  String _messageFor(Object error) {
    if (error is native.WorkspaceFileError) {
      return switch (error.kind) {
        native.WorkspaceFileErrorKind.unsupported => 'File cannot be previewed',
        native.WorkspaceFileErrorKind.notFound => 'File not found',
        native.WorkspaceFileErrorKind.outsideWorkspace =>
          'File is outside the workspace',
        native.WorkspaceFileErrorKind.protectedPath => 'File is protected',
        _ => 'File operation failed',
      };
    }
    return 'File operation failed';
  }
}

class MarkdownViewerReference {
  const MarkdownViewerReference({required this.path, this.fragment});

  final String path;
  final String? fragment;
}

@visibleForTesting
MarkdownViewerReference? resolveMarkdownViewerReference({
  required String currentMarkdownPath,
  required String rawUrl,
}) {
  final uri = Uri.tryParse(rawUrl.trim());
  if (uri == null || uri.hasScheme || uri.hasAuthority) return null;
  try {
    final rawPath = Uri.decodeComponent(uri.path).replaceAll('\\', '/');
    if (p.posix.isAbsolute(rawPath)) return null;
    final current = p.posix.normalize(
      currentMarkdownPath.replaceAll('\\', '/'),
    );
    final targetPath = rawPath.isEmpty
        ? current
        : p.posix.normalize(p.posix.join(p.posix.dirname(current), rawPath));
    if (targetPath == '..' || targetPath.startsWith('../')) return null;
    if (!isWorkspaceMarkdownFilePath(targetPath)) return null;
    final fragment = uri.fragment.trim();
    return MarkdownViewerReference(
      path: targetPath,
      fragment: fragment.isEmpty ? null : Uri.decodeComponent(fragment),
    );
  } on FormatException {
    return null;
  }
}

String _markdownHeadingSlug(String heading) {
  return heading
      .trim()
      .toLowerCase()
      .replaceAll(RegExp(r'[`*_~]'), '')
      .replaceAll(RegExp(r'[^\p{L}\p{N}\s-]', unicode: true), '')
      .replaceAll(RegExp(r'\s+'), '-')
      .replaceAll(RegExp(r'-+'), '-');
}

@visibleForTesting
int? markdownViewerReferenceOffset(String content, String fragment) {
  final target = fragment.trim().toLowerCase();
  final headingPattern = RegExp(r'^(#{1,6})\s+(.+?)\s*#*\s*$', multiLine: true);
  for (final match in headingPattern.allMatches(content)) {
    final heading = match.group(2) ?? '';
    if (_markdownHeadingSlug(heading) == target) return match.start;
  }
  return null;
}

@visibleForTesting
String? markdownViewerReferenceSection(String content, String? fragment) {
  if (fragment == null || fragment.trim().isEmpty) return content;
  final target = fragment.trim().toLowerCase();
  final headingPattern = RegExp(r'^(#{1,6})\s+(.+?)\s*#*\s*$', multiLine: true);
  final headings = headingPattern.allMatches(content).toList(growable: false);
  for (var index = 0; index < headings.length; index += 1) {
    final heading = headings[index];
    if (_markdownHeadingSlug(heading.group(2) ?? '') != target) continue;
    final level = heading.group(1)!.length;
    var end = content.length;
    for (var next = index + 1; next < headings.length; next += 1) {
      if (headings[next].group(1)!.length <= level) {
        end = headings[next].start;
        break;
      }
    }
    return content.substring(heading.start, end).trimRight();
  }
  return null;
}

@visibleForTesting
List<int> markdownViewerSearchMatchOffsets(String content, String query) {
  final needle = query.trim().toLowerCase();
  if (needle.isEmpty || content.isEmpty) {
    return const <int>[];
  }
  final haystack = content.toLowerCase();
  final offsets = <int>[];
  var start = 0;
  while (start <= haystack.length - needle.length) {
    final match = haystack.indexOf(needle, start);
    if (match < 0) {
      break;
    }
    offsets.add(match);
    start = match + needle.length;
  }
  return offsets;
}

@visibleForTesting
bool shouldUpdateMarkdownViewerDirtyContent({
  required String? currentContent,
  required String dirtyEditorContent,
  required bool loading,
  required Object? loadError,
  required bool usingDirtyEditorContent,
}) {
  return loading ||
      loadError != null ||
      !usingDirtyEditorContent ||
      currentContent != dirtyEditorContent;
}

class const _MarkdownViewerSearchBar({
  required final TextEditingController controller,
  required final FocusNode focusNode,
  required final int matchCount,
  required final int matchIndex,
  required final ValueChanged<String> onChanged,
  required final VoidCallback onPrevious,
  required final VoidCallback onNext,
  required final VoidCallback onClose,
}) extends StatelessWidget {
  KeyEventResult _handleKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent) {
      return KeyEventResult.ignored;
    }
    if (event.logicalKey == LogicalKeyboardKey.escape) {
      onClose();
      return KeyEventResult.handled;
    }
    if (event.logicalKey == LogicalKeyboardKey.enter ||
        event.logicalKey == LogicalKeyboardKey.f3) {
      if (HardwareKeyboard.instance.isShiftPressed) {
        onPrevious();
      } else {
        onNext();
      }
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    final label = controller.text.isEmpty
        ? null
        : matchCount == 0
        ? 'No results'
        : '${matchIndex + 1}/$matchCount';
    return DecoratedBox(
      decoration: const BoxDecoration(
        color: AleraTokens.surface,
        border: Border(bottom: BorderSide(color: AleraTokens.borderSubtle)),
      ),
      child: Padding(
        padding: const EdgeInsets.all(AleraTokens.space4),
        child: Focus(
          onKeyEvent: _handleKey,
          child: Row(
            children: <Widget>[
              Expanded(
                child: AleraTextField(
                  controller: controller,
                  focusNode: focusNode,
                  hintText: 'Find in Preview',
                  prefixIcon: AleraIcons.search,
                  dense: true,
                  fillColor: AleraTokens.surfaceVariant,
                  onChanged: onChanged,
                ),
              ),
              if (label != null) ...<Widget>[
                const SizedBox(width: AleraTokens.space8),
                Text(label, style: AleraTokens.monoStyle),
              ],
              const SizedBox(width: AleraTokens.space4),
              AleraIconButton(
                tooltip: 'Previous Match',
                icon: AleraIcons.chevronUp,
                onPressed: matchCount == 0 ? null : onPrevious,
                minSize: AleraTokens.space32,
              ),
              AleraIconButton(
                tooltip: 'Next Match',
                icon: AleraIcons.chevronDown,
                onPressed: matchCount == 0 ? null : onNext,
                minSize: AleraTokens.space32,
              ),
              AleraIconButton(
                tooltip: 'Close Search',
                icon: AleraIcons.close,
                onPressed: onClose,
                minSize: AleraTokens.space32,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

@visibleForTesting
bool isMarkdownMermaidFence(String language) {
  final normalized = language.trim().toLowerCase();
  if (normalized.isEmpty) {
    return false;
  }
  final name = normalized.split(RegExp(r'\s+')).first;
  return name == 'mermaid' || name == 'mmd' || name == 'merman';
}

class const _MarkdownViewerTable({
  required final List<CustomTableRow> rows,
  required final TextStyle textStyle,
  required final GptMarkdownConfig config,
  required final List<InlinePattern>? searchPatterns,
  required final String workspacePath,
  required final String markdownPath,
}) extends StatefulWidget {
  @override
  State<_MarkdownViewerTable> createState() => _MarkdownViewerTableState();
}

class _MarkdownViewerTableState extends State<_MarkdownViewerTable> {
  late final ScrollController _horizontalController;

  Future<void> _copyFormattedTable() async {
    try {
      final resolver = MarkdownClipboardImageLoader(
        workspacePath: widget.workspacePath,
        markdownPath: widget.markdownPath,
      );
      final data = await markdownRichClipboardTableWithMedia(
        rows: <MarkdownRichTableRow>[
          for (final row in widget.rows)
            MarkdownRichTableRow(
              cells: <String>[for (final field in row.fields) field.data],
              isHeader: row.isHeader,
            ),
        ],
        imageResolver: resolver.load,
      );
      final rich = await const MarkdownRichClipboard().copy(data);
      if (mounted) {
        AleraToast.show(
          context,
          message: rich
              ? 'Copied table with formatting'
              : 'Copied table as text',
        );
      }
    } catch (_) {
      if (mounted) {
        AleraToast.show(context, message: 'Cannot copy table', tone: .error);
      }
    }
  }

  @override
  void initState() {
    super.initState();
    _horizontalController = ScrollController(keepScrollOffset: false);
    _resetHorizontalPositionNextFrame();
  }

  @override
  void dispose() {
    _horizontalController.dispose();
    super.dispose();
  }

  void _resetHorizontalPositionNextFrame() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_horizontalController.hasClients) {
        return;
      }
      final position = _horizontalController.position;
      if (position.pixels != position.minScrollExtent) {
        _horizontalController.jumpTo(position.minScrollExtent);
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    if (widget.rows.isEmpty) {
      return const SizedBox.shrink();
    }
    final columnCount = widget.rows
        .map((row) => row.fields.length)
        .fold<int>(0, (current, count) => count > current ? count : current);
    if (columnCount == 0) {
      return const SizedBox.shrink();
    }

    return SelectionContainer.disabled(
      child: SelectionArea(
        contextMenuBuilder: (menuContext, region) => AleraTextSelectionToolbar(
          anchors: region.contextMenuAnchors,
          buttonItems: <ContextMenuButtonItem>[
            ...region.contextMenuButtonItems,
            ContextMenuButtonItem(
              label: 'Copy table with formatting',
              onPressed: () => unawaited(_copyFormattedTable()),
            ),
          ],
        ),
        child: Container(
          margin: const EdgeInsets.symmetric(vertical: AleraTokens.space8),
          decoration: BoxDecoration(
            border: Border.all(color: AleraTokens.borderSubtle),
            borderRadius: BorderRadius.circular(AleraTokens.radiusSm),
          ),
          clipBehavior: Clip.antiAlias,
          child: LayoutBuilder(
            builder: (context, constraints) {
              final minWidth = constraints.hasBoundedWidth
                  ? constraints.maxWidth
                  : 0.0;
              return Stack(
                children: <Widget>[
                  Scrollbar(
                    key: const ValueKey<String>('markdown-table-x-scrollbar'),
                    controller: _horizontalController,
                    thumbVisibility: true,
                    trackVisibility: true,
                    thickness: 8,
                    radius: const Radius.circular(4),
                    interactive: true,
                    scrollbarOrientation: ScrollbarOrientation.bottom,
                    notificationPredicate: (notification) =>
                        notification.metrics.axis == Axis.horizontal,
                    child: SingleChildScrollView(
                      key: const ValueKey<String>(
                        'markdown-table-x-scrollview',
                      ),
                      controller: _horizontalController,
                      scrollDirection: Axis.horizontal,
                      padding: const EdgeInsets.only(
                        bottom: AleraTokens.space16,
                      ),
                      child: ConstrainedBox(
                        constraints: BoxConstraints(minWidth: minWidth),
                        child: Table(
                          defaultColumnWidth: const IntrinsicColumnWidth(),
                          border: const TableBorder(
                            horizontalInside: BorderSide(
                              color: AleraTokens.borderSubtle,
                            ),
                            verticalInside: BorderSide(
                              color: AleraTokens.borderSubtle,
                            ),
                          ),
                          children: <TableRow>[
                            for (final row in widget.rows)
                              TableRow(
                                decoration: row.isHeader
                                    ? const BoxDecoration(
                                        color: AleraTokens.surfaceElevated,
                                      )
                                    : null,
                                children: <Widget>[
                                  for (
                                    var column = 0;
                                    column < columnCount;
                                    column += 1
                                  )
                                    _buildCell(context, row, column),
                                ],
                              ),
                          ],
                        ),
                      ),
                    ),
                  ),
                  Positioned(
                    top: 2,
                    right: 2,
                    child: AleraIconButton(
                      key: const ValueKey<String>(
                        'markdown-table-copy-formatted',
                      ),
                      tooltip: 'Copy table with formatting',
                      icon: AleraIcons.copy,
                      minSize: 28,
                      backgroundColor: AleraTokens.surfaceElevated,
                      onPressed: () => unawaited(_copyFormattedTable()),
                    ),
                  ),
                ],
              );
            },
          ),
        ),
      ),
    );
  }

  Widget _buildCell(BuildContext context, CustomTableRow row, int column) {
    if (column >= row.fields.length) {
      return const SizedBox.shrink();
    }
    final field = row.fields[column];
    final style = row.isHeader
        ? widget.textStyle.copyWith(fontWeight: FontWeight.w600)
        : widget.textStyle;
    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space12,
        vertical: AleraTokens.space8,
      ),
      child: GptMarkdown(
        field.data,
        style: style,
        textAlign: field.alignment,
        textDirection: widget.config.textDirection,
        textScaler: widget.config.textScaler,
        followLinkColor: widget.config.followLinkColor,
        onLinkTap: widget.config.onLinkTap,
        latexWorkaround: widget.config.latexWorkaround,
        latexBuilder: widget.config.latexBuilder,
        codeBuilder: widget.config.codeBuilder,
        sourceTagBuilder: widget.config.sourceTagBuilder,
        inlineCodeBuilder: widget.config.inlineCodeBuilder,
        linkBuilder: widget.config.linkBuilder,
        imageBuilder: widget.config.imageBuilder,
        orderedListBuilder: widget.config.orderedListBuilder,
        unOrderedListBuilder: widget.config.unOrderedListBuilder,
        maxLines: widget.config.maxLines,
        overflow: widget.config.overflow,
        components: widget.config.components,
        inlineComponents: widget.config.inlineComponents,
        tableBuilder: widget.config.tableBuilder,
        inlinePatterns: widget.searchPatterns,
        isStreaming: false,
      ),
    );
  }
}

class const _MarkdownViewerCopyableImage({
  required final String workspacePath,
  required final String? markdownPath,
  required final String imageUrl,
  final double? width,
  final double? height,
}) extends StatefulWidget {
  @override
  State<_MarkdownViewerCopyableImage> createState() =>
      _MarkdownViewerCopyableImageState();
}

class _MarkdownViewerCopyableImageState
    extends State<_MarkdownViewerCopyableImage> {
  bool _copying = false;

  Future<void> _copyImage() async {
    final markdownPath = widget.markdownPath;
    if (markdownPath == null || _copying) return;
    setState(() => _copying = true);
    try {
      final image = await MarkdownClipboardImageLoader(
        workspacePath: widget.workspacePath,
        markdownPath: markdownPath,
      ).load(widget.imageUrl);
      if (image == null) throw StateError('Image is unavailable');
      final png = await markdownClipboardPngBytes(image);
      if (png == null) throw StateError('Image cannot be rasterized');
      await const MarkdownRichClipboard().copyPng(png);
      if (mounted) AleraToast.show(context, message: 'Copied image');
    } catch (_) {
      if (mounted) {
        AleraToast.show(context, message: 'Cannot copy image', tone: .error);
      }
    } finally {
      if (mounted) setState(() => _copying = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    return Stack(
      children: <Widget>[
        ConstrainedBox(
          constraints: const BoxConstraints(minWidth: 40, minHeight: 40),
          child: buildMarkdownViewerImage(
            workspacePath: widget.workspacePath,
            markdownPath: widget.markdownPath,
            imageUrl: widget.imageUrl,
            width: widget.width,
            height: widget.height,
          ),
        ),
        Positioned(
          top: 4,
          right: 4,
          child: AleraIconButton(
            key: const ValueKey<String>('markdown-image-copy'),
            tooltip: 'Copy image',
            icon: _copying ? AleraIcons.loading : AleraIcons.copy,
            backgroundColor: AleraTokens.surfaceElevated,
            minSize: 28,
            onPressed: _copying ? null : () => unawaited(_copyImage()),
          ),
        ),
      ],
    );
  }
}

class const _MarkdownViewerMermaidBlock({
  required final WorkspaceFileService workspaceFiles,
  required final String source,
  required final String diagramId,
}) extends StatefulWidget {
  @override
  State<_MarkdownViewerMermaidBlock> createState() =>
      _MarkdownViewerMermaidBlockState();
}

class _MarkdownViewerMermaidBlockState
    extends State<_MarkdownViewerMermaidBlock> {
  String? _svg;
  Object? _error;
  bool _loading = true;
  int _generation = 0;

  Future<void> _copyDiagram() async {
    final svg = _svg;
    if (svg == null) return;
    try {
      final png = await markdownClipboardRasterizeSvg(svg);
      if (png == null) throw StateError('Cannot rasterize Mermaid');
      await const MarkdownRichClipboard().copyPng(png.bytes);
      if (mounted) {
        AleraToast.show(context, message: 'Copied diagram as image');
      }
    } catch (_) {
      if (mounted) {
        AleraToast.show(context, message: 'Cannot copy diagram', tone: .error);
      }
    }
  }

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void didUpdateWidget(covariant _MarkdownViewerMermaidBlock oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.source != widget.source ||
        oldWidget.diagramId != widget.diagramId) {
      unawaited(_load());
    }
  }

  @override
  Widget build(BuildContext context) {
    Widget child;
    if (_loading) {
      child = const Padding(
        padding: EdgeInsets.all(AleraTokens.space24),
        child: Center(child: CircularProgressIndicator(strokeWidth: 2)),
      );
    } else if (_svg case final svg?) {
      child = Padding(
        key: const ValueKey<String>('markdown-mermaid-diagram'),
        padding: const EdgeInsets.all(AleraTokens.space16),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: 640),
          child: Center(
            child: SvgPicture.string(
              prepareMermanSvgForFlutterSvg(svg),
              key: ValueKey<String>('markdown-mermaid-svg:' + widget.diagramId),
              fit: BoxFit.contain,
            ),
          ),
        ),
      );
    } else {
      child = Padding(
        padding: const EdgeInsets.all(AleraTokens.space12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            Text(
              'Mermaid diagram cannot be rendered',
              style: Theme.of(context).textTheme.bodySmall
                  ?.copyWith(color: AleraTokens.error),
            ),
            const SizedBox(height: AleraTokens.space4),
            _MarkdownViewerCodeBlock(
              language: 'mermaid',
              code: widget.source,
              searchQuery: '',
            ),
          ],
        ),
      );
    }

    return Container(
      margin: const EdgeInsets.symmetric(vertical: AleraTokens.space8),
      decoration: BoxDecoration(
        color: AleraTokens.surfaceVariant,
        border: Border.all(
          color: _error == null ? AleraTokens.borderSubtle : AleraTokens.error,
        ),
        borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
      ),
      clipBehavior: Clip.antiAlias,
      child: _svg == null
          ? child
          : Stack(
              children: <Widget>[
                child,
                Positioned(
                  top: 4,
                  right: 4,
                  child: AleraIconButton(
                    key: const ValueKey<String>('markdown-diagram-copy-image'),
                    tooltip: 'Copy diagram as image',
                    icon: AleraIcons.copy,
                    backgroundColor: AleraTokens.surfaceElevated,
                    minSize: 28,
                    onPressed: () => unawaited(_copyDiagram()),
                  ),
                ),
              ],
            ),
    );
  }

  Future<void> _load() async {
    final generation = ++_generation;
    if (mounted) {
      setState(() {
        _svg = null;
        _error = null;
        _loading = true;
      });
    }
    try {
      final svg = await widget.workspaceFiles.renderMermanSource(
        source: widget.source,
        diagramId: widget.diagramId,
      );
      if (!mounted || generation != _generation) {
        return;
      }
      setState(() {
        _svg = svg;
        _error = null;
        _loading = false;
      });
    } catch (error) {
      if (!mounted || generation != _generation) {
        return;
      }
      setState(() {
        _svg = null;
        _error = error;
        _loading = false;
      });
    }
  }
}

class const _MarkdownViewerCodeBlock({
  required final String language,
  required final String code,
  required final String searchQuery,
}) extends StatefulWidget {
  @override
  State<_MarkdownViewerCodeBlock> createState() =>
      _MarkdownViewerCodeBlockState();
}

class _MarkdownViewerCodeBlockState extends State<_MarkdownViewerCodeBlock> {
  late final ScrollController _horizontalController;

  @override
  void initState() {
    super.initState();
    _horizontalController = ScrollController(keepScrollOffset: false);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_horizontalController.hasClients) {
        return;
      }
      final position = _horizontalController.position;
      if (position.pixels != position.minScrollExtent) {
        _horizontalController.jumpTo(position.minScrollExtent);
      }
    });
  }

  @override
  void dispose() {
    _horizontalController.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final language = widget.language.trim();
    return SelectionContainer.disabled(
      child: SelectionArea(
        contextMenuBuilder: AleraTextSelectionToolbar.selectableRegion,
        child: Container(
          margin: const EdgeInsets.symmetric(vertical: AleraTokens.space8),
          decoration: BoxDecoration(
            color: AleraTokens.surfaceVariant,
            border: Border.all(color: AleraTokens.borderSubtle),
            borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
          ),
          clipBehavior: Clip.antiAlias,
          child: Column(
            crossAxisAlignment: .stretch,
            children: <Widget>[
              if (language.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(
                    left: AleraTokens.space12,
                    top: AleraTokens.space6,
                    right: AleraTokens.space4,
                    bottom: AleraTokens.space4,
                  ),
                  child: Row(
                    children: <Widget>[
                      Expanded(
                        child: Text(
                          language,
                          style: Theme.of(context).textTheme.labelSmall
                              ?.copyWith(
                                color: AleraTokens.foregroundMuted,
                                fontFamily: 'JetBrains Mono',
                              ),
                        ),
                      ),
                      AleraIconButton(
                        tooltip: 'Copy code',
                        icon: AleraIcons.copy,
                        minSize: AleraTokens.space32,
                        onPressed: () => unawaited(
                          Clipboard.setData(ClipboardData(text: widget.code)),
                        ),
                      ),
                    ],
                  ),
                ),
              Scrollbar(
                key: const ValueKey<String>('markdown-code-x-scrollbar'),
                controller: _horizontalController,
                thumbVisibility: true,
                trackVisibility: true,
                thickness: 8,
                radius: const Radius.circular(4),
                interactive: true,
                scrollbarOrientation: ScrollbarOrientation.bottom,
                notificationPredicate: (notification) =>
                    notification.metrics.axis == Axis.horizontal,
                child: SingleChildScrollView(
                  controller: _horizontalController,
                  scrollDirection: Axis.horizontal,
                  padding: const EdgeInsets.fromLTRB(
                    AleraTokens.space16,
                    AleraTokens.space12,
                    AleraTokens.space16,
                    AleraTokens.space24,
                  ),
                  child: AleraSearchHighlightedText(
                    text: widget.code,
                    query: widget.searchQuery,
                    style:
                        Theme.of(context).textTheme.bodySmall?.copyWith(
                          color: AleraTokens.foreground,
                          fontFamily: 'JetBrains Mono',
                        ) ??
                        const TextStyle(
                          color: AleraTokens.foreground,
                          fontFamily: 'JetBrains Mono',
                        ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class const _MarkdownViewerFileBar({
  required final String path,
  required final bool loading,
  required final bool searchOpen,
  required final VoidCallback onSearch,
  required final VoidCallback onRefresh,
  required final VoidCallback? onCopyFormatted,
  required final VoidCallback onOpenEditor,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return SizedBox(
      height: AleraTokens.sidebarHeaderHeight,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
        child: Row(
          children: <Widget>[
            AleraFileIcon(
              pathOrName: path,
              kind: .file,
              size: 16,
              fallbackColor: AleraTokens.foregroundMuted,
            ),
            const SizedBox(width: AleraTokens.space8),
            Expanded(
              child: Text(
                path,
                maxLines: 1,
                overflow: .ellipsis,
                style: Theme.of(context).textTheme.bodySmall?.copyWith(
                  color: AleraTokens.foregroundMuted,
                  fontFamily: 'JetBrains Mono',
                ),
              ),
            ),
            const SizedBox(width: AleraTokens.space8),
            AleraIconButton(
              tooltip: searchOpen ? 'Focus preview search' : 'Search preview',
              icon: AleraIcons.search,
              iconColor: searchOpen
                  ? AleraTokens.accent
                  : AleraTokens.foregroundMuted,
              onPressed: onSearch,
            ),
            const SizedBox(width: AleraTokens.space2),
            AleraIconButton(
              tooltip: loading ? 'Refreshing preview' : 'Refresh preview',
              icon: loading ? AleraIcons.loading : AleraIcons.refresh,
              onPressed: loading ? null : onRefresh,
            ),
            const SizedBox(width: AleraTokens.space2),
            AleraIconButton(
              key: const ValueKey<String>('markdown-preview-copy-formatted'),
              tooltip: 'Copy document with formatting',
              icon: AleraIcons.copy,
              onPressed: onCopyFormatted,
            ),
            const SizedBox(width: AleraTokens.space2),
            AleraIconButton(
              tooltip: 'Open source file',
              icon: AleraIcons.code,
              onPressed: onOpenEditor,
            ),
          ],
        ),
      ),
    );
  }
}

class const _MarkdownViewerMessage({required final String message})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Center(
      child: Text(
        message,
        style: Theme.of(context).textTheme.bodyMedium
            ?.copyWith(color: AleraTokens.foregroundMuted),
      ),
    );
  }
}
