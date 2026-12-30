import 'dart:async';
import 'dart:io';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_chat_platform.dart';
import 'management_code_highlight.dart';
import 'management_file_access.dart';
import 'management_file_lines.dart';
import 'management_localizations.dart';
import 'management_markdown.dart';
import 'management_place_line.dart';
import 'management_transcript_line.dart' show ManagementSpinner;

/// Shows a file of a message in a tab where the app has some, and over the
/// window elsewhere. What Alera cannot show goes to its own program. [place]
/// says which worktree it belongs to. The one that is open stays so for a link
/// in the words of a message.
Future<void> openManagementFile(
  BuildContext context,
  ManagementFileAccess access,
  ManagementAttachment item, {
  int? line,
  String? place,
  bool fromLink = false,
}) async {
  final platform = access.platform();
  final path = access.local ? item.path : null;
  _Shown shown;
  if (item.image && (item.bytes != null || path != null)) {
    final bytes = item.bytes;
    shown = _Picture(
      bytes == null ? FileImage(File(path!)) : MemoryImage(bytes),
    );
  } else if (path != null) {
    final stat = await FileStat.stat(path);
    if (!context.mounted) return;
    if (stat.type == FileSystemEntityType.notFound) {
      shown = const _Note('The file is no longer there.');
    } else if (stat.type == FileSystemEntityType.directory ||
        stat.type != FileSystemEntityType.file) {
      final open = managementFileRuns(path, stat)
          ? platform.revealFile
          : platform.openFile;
      if (await open?.call(path) ?? false) return;
      shown = const _Note('The file could not be opened.');
    } else if (platform.viewFile?.call(path) case final view?) {
      shown = _View(view);
    } else {
      final text = await _head(path);
      if (text != null) {
        shown = text;
      } else {
        final runs = managementFileRuns(path, stat);
        final open = runs ? platform.revealFile : platform.openFile;
        if (await open?.call(path) ?? false) return;
        shown = const _Note('The file could not be opened.');
      }
    }
  } else {
    shown = const _Loading();
  }
  if (path != null && shown is! _Note) {
    if (await platform.openWorkspaceFile?.call(
          path,
          line: line,
          stay: fromLink,
        ) ??
        false) {
      if (context.mounted) ManagementFileScope.shown(context);
      return;
    }
  }
  if (!context.mounted) return;
  if (platform.showFile case final show? when shown is! _Note) {
    ManagementFileScope.shown(context);
    show(
      ManagementOpenFile(
        id: path ?? '${item.messageId}/${item.ref}/${item.name}',
        name: item.name,
        place: place,
        view: ManagementFilePreview._(
          key: UniqueKey(),
          access: access,
          platform: platform,
          item: item,
          path: path,
          shown: shown,
          line: line,
          place: place,
        ),
      ),
    );
    return;
  }
  final narrow = MediaQuery.sizeOf(context).width < 600;
  final locale = managementLocale(context);
  await showDialog<void>(
    context: context,
    builder: (_) => ManagementLocaleScope(
      locale: locale,
      child: Dialog(
        insetPadding: EdgeInsets.all(narrow ? 12 : 32),
        clipBehavior: Clip.antiAlias,
        child: ManagementFilePreview._(
          access: access,
          platform: platform,
          item: item,
          path: path,
          shown: shown,
          line: line,
          place: place,
          inDialog: true,
        ),
      ),
    ),
  );
}

Future<_Shown?> _head(String path) async {
  try {
    final file = await File(path).open();
    try {
      final bytes = await file.read(managementTextLimit + 1);
      return _textOf(bytes);
    } finally {
      await file.close();
    }
  } on FileSystemException {
    return null;
  }
}

_Text? _textOf(Uint8List bytes) {
  final cut = bytes.length > managementTextLimit;
  final text = managementFileText(
    cut ? Uint8List.sublistView(bytes, 0, managementTextLimit) : bytes,
  );
  return text == null ? null : _Text(text.replaceAll('\r\n', '\n'), cut: cut);
}

sealed class _Shown {
  const _Shown();
}

class _Loading extends _Shown {
  const _Loading();
}

class _Note extends _Shown {
  const _Note(this.text);
  final String text;
}

class _Picture extends _Shown {
  const _Picture(this.image);
  final ImageProvider image;
}

class _View extends _Shown {
  const _View(this.view);
  final Widget view;
}

class _Text extends _Shown {
  const _Text(this.text, {required this.cut});
  final String text;
  final bool cut;
}

/// A picture or a text with what can be done with it.
class ManagementFilePreview extends StatefulWidget {
  const ManagementFilePreview._({
    super.key,
    required this.access,
    required this.platform,
    required this.item,
    required this.path,
    required this.shown,
    this.line,
    this.place,
    this.inDialog = false,
  });
  final bool inDialog;
  final ManagementFileAccess access;

  /// Kept, because a tab outlives the chat that opened it.
  final ManagementChatPlatform platform;
  final ManagementAttachment item;
  final String? path;
  final _Shown shown;

  /// Where to begin.
  final int? line;
  final String? place;

  @override
  State<ManagementFilePreview> createState() => _ManagementFilePreviewState();
}

class _ManagementFilePreviewState extends State<ManagementFilePreview> {
  static const _largest = 25 * 1024 * 1024;
  static const _step = 1.4;
  late var _shown = widget.shown;
  final _place = TransformationController();
  Uint8List? _bytes;
  late bool _source = widget.line != null;

  @override
  void initState() {
    super.initState();
    _bytes = widget.item.bytes;
    if (_shown is _Loading) unawaited(_load());
  }

  @override
  void dispose() {
    _place.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    _Shown shown;
    try {
      final item = widget.item;
      final bytes = _bytes ?? await widget.access.fetch(item, _largest);
      _bytes = bytes;
      shown = bytes == null
          ? const _Note('This file is too large to show here.')
          : item.image
          ? _Picture(MemoryImage(bytes))
          : _textOf(bytes) ?? const _Note('This file cannot be shown here.');
    } on Object {
      shown = const _Note('The file could not be loaded.');
    }
    if (mounted) setState(() => _shown = shown);
  }

  void _zoom(double by, Size size) {
    final now = _place.value.getMaxScaleOnAxis();
    final next = (now * by).clamp(0.5, 12.0);
    if (next == now) return;
    final center = _place.toScene(size.center(Offset.zero));
    final factor = next / now;
    _place.value = _place.value.clone()
      ..translateByDouble(center.dx, center.dy, 0, 1)
      ..scaleByDouble(factor, factor, 1, 1)
      ..translateByDouble(-center.dx, -center.dy, 0, 1);
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final platform = widget.platform;
    final path = widget.path;
    final bytes = _bytes;
    final shown = _shown;
    final markdown =
        shown is _Text &&
        RegExp(
          r'\.(md|markdown)$',
          caseSensitive: false,
        ).hasMatch(widget.item.name);
    Widget button(IconData icon, String label, VoidCallback action) =>
        IconButton(
          tooltip: managementText(context, label),
          onPressed: action,
          iconSize: 18,
          icon: Icon(icon),
        );
    final buttons = [
      if (markdown)
        button(
          _source ? Icons.article_outlined : Icons.code,
          _source ? 'Show Preview' : 'Show Source',
          () => setState(() => _source = !_source),
        ),
      if (shown is _Text)
        button(
          Icons.copy,
          'Copy All',
          () => unawaited(Clipboard.setData(ClipboardData(text: shown.text))),
        ),
      if (path != null && shown is! _Note)
        if (managementFileRuns(path, FileStat.statSync(path)))
          if (platform.revealFile case final reveal?)
            button(
              Icons.folder_open,
              'Show in Folder',
              () => unawaited(reveal(path)),
            )
          else
            const SizedBox.shrink()
        else if (platform.openFile case final open?)
          button(
            Icons.open_in_new,
            'Open With Default App',
            () => unawaited(open(path)),
          ),
      if (platform.exportFile case final export?
          when path == null && bytes != null)
        button(
          platform.exportLabel == null ? Icons.ios_share : Icons.download,
          platform.exportLabel ?? 'Open in Another App',
          () => unawaited(export(widget.item.name, bytes)),
        ),
      if (widget.inDialog)
        button(Icons.close, 'Close', () => Navigator.of(context).pop()),
    ];
    final body = switch (shown) {
      _Loading() => const Center(child: ManagementSpinner.indeterminate()),
      _Note(:final text) => _note(context, text),
      _View(:final view) => view,
      _Picture(:final image) => _picture(context, image),
      _Text() => _text(context, shown, markdown && !_source),
    };
    return Material(
      color: colors.surface,
      child: ConstrainedBox(
        constraints: BoxConstraints(
          maxHeight: shown is _Note ? 220 : double.infinity,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 4, 4, 4),
              child: Row(
                children: [
                  Expanded(
                    child: Row(
                      children: [
                        Flexible(
                          child: Tooltip(
                            message: path ?? widget.item.name,
                            child: Text(
                              widget.item.name,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: theme.textTheme.titleSmall,
                            ),
                          ),
                        ),
                        if (widget.place case final place?) ...[
                          const SizedBox(width: 12),
                          Flexible(
                            child: ManagementPlaceLine(
                              icon: Icons.folder_outlined,
                              text: place,
                            ),
                          ),
                        ],
                      ],
                    ),
                  ),
                  ...buttons,
                ],
              ),
            ),
            Divider(height: 1, color: colors.outlineVariant),
            if (shown is _Text && shown.cut)
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
                child: ManagementText(
                  'Only the first part of this file is shown.',
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: colors.onSurfaceVariant,
                  ),
                ),
              ),
            Expanded(child: body),
          ],
        ),
      ),
    );
  }

  Widget _note(BuildContext context, String text) => Center(
    child: Padding(
      padding: const EdgeInsets.all(16),
      child: ManagementText(text, textAlign: TextAlign.center),
    ),
  );

  Widget _picture(BuildContext context, ImageProvider image) => LayoutBuilder(
    builder: (context, constraints) => Stack(
      fit: StackFit.expand,
      children: [
        GestureDetector(
          onDoubleTap: () => _place.value = Matrix4.identity(),
          child: InteractiveViewer(
            transformationController: _place,
            minScale: 0.5,
            maxScale: 12,
            child: Padding(
              padding: const EdgeInsets.all(16),
              child: Image(
                image: image,
                fit: BoxFit.scaleDown,
                semanticLabel: widget.item.name,
                errorBuilder: (context, _, _) =>
                    _note(context, 'The picture could not be shown.'),
              ),
            ),
          ),
        ),
        Positioned(
          right: 12,
          bottom: 12,
          child: Material(
            color: Theme.of(context).colorScheme.secondaryContainer,
            borderRadius: BorderRadius.circular(8),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                for (final (icon, label, action) in [
                  (
                    Icons.zoom_out,
                    'Zoom Out',
                    () => _zoom(1 / _step, constraints.biggest),
                  ),
                  (
                    Icons.fit_screen_outlined,
                    'Fit to Window',
                    () => _place.value = Matrix4.identity(),
                  ),
                  (
                    Icons.zoom_in,
                    'Zoom In',
                    () => _zoom(_step, constraints.biggest),
                  ),
                ])
                  IconButton(
                    tooltip: managementText(context, label),
                    iconSize: 18,
                    onPressed: action,
                    icon: Icon(icon),
                  ),
              ],
            ),
          ),
        ),
      ],
    ),
  );

  Widget _text(BuildContext context, _Text shown, bool markdown) {
    if (markdown) {
      return SingleChildScrollView(
        padding: const EdgeInsets.all(16),
        child: ManagementMarkdown(source: shown.text),
      );
    }
    if (widget.line case final line?) {
      return ManagementFileLines(text: shown.text, line: line);
    }
    final brightness = Theme.of(context).brightness;
    final base = managementCodeBase(brightness)
        .copyWith(color: Theme.of(context).colorScheme.onSurface, height: 1.5);
    final code = highlightManagementCode(
      shown.text,
      widget.item.name.split('.').last,
      brightness,
    );
    if (code != null) {
      return SingleChildScrollView(
        padding: const EdgeInsets.all(16),
        child: SelectableText.rich(code, style: base),
      );
    }
    // One paragraph of a whole megabyte would stop the window.
    final lines = shown.text.split('\n');
    return SelectionArea(
      child: Scrollbar(
        child: ListView.builder(
          primary: true,
          padding: const EdgeInsets.all(16),
          itemCount: lines.length,
          itemBuilder: (_, index) => Text(lines[index], style: base),
        ),
      ),
    );
  }
}
