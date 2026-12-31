import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_file_access.dart';
import 'management_file_preview.dart';
import 'management_localizations.dart';
import 'management_place_line.dart';
import 'management_web_links.dart';

/// Draws names of files in words as links, for one state that draws them.
class ManagementFileLinkSpans {
  final _taps = <ManagementFileLink, TapGestureRecognizer>{};
  var _links = const <ManagementFileLink>[];
  BuildContext? _context;

  /// Before all spans of one drawing. Only what opens on this device leads
  /// somewhere.
  void begin(BuildContext context, List<ManagementFileLink> links) {
    dispose();
    _context = context;
    final access = links.isEmpty ? null : ManagementFileScope.of(context);
    _links = [
      for (final link in links)
        if (access != null && link.files.any((each) => access.opens(each.file)))
          link,
    ];
  }

  TextSpan span(String text, TextStyle? style) {
    final pieces = ManagementFileLink.split(text, _links);
    if (!pieces.any((piece) => piece.$2 != null)) {
      return TextSpan(text: text, style: style);
    }
    return TextSpan(
      style: style,
      children: [
        for (final (words, link) in pieces)
          TextSpan(
            text: words,
            style: link == null
                ? null
                : const TextStyle(
                    color: ManagementColors.link,
                    decoration: TextDecoration.underline,
                    decorationColor: ManagementColors.link,
                  ),
            mouseCursor: link == null ? null : SystemMouseCursors.click,
            recognizer: link == null ? null : _tap(link),
          ),
      ],
    );
  }

  TapGestureRecognizer _tap(ManagementFileLink link) => _taps.putIfAbsent(
    link,
    () => TapGestureRecognizer()
      ..onTapUp = (tap) {
        final context = _context;
        if (context == null || !context.mounted) return;
        unawaited(openManagementFileLink(context, link, tap.globalPosition));
      },
  );

  void dispose() {
    for (final tap in _taps.values) {
      tap.dispose();
    }
    _taps.clear();
  }
}

/// Words without Markdown whose names of files and addresses are links.
class ManagementLinkedWords extends StatefulWidget {
  const ManagementLinkedWords({
    super.key,
    required this.text,
    required this.links,
    this.before = const [],
    this.style,
  });
  final String text;
  final List<ManagementFileLink> links;
  final List<InlineSpan> before;
  final TextStyle? style;

  @override
  State<ManagementLinkedWords> createState() => _ManagementLinkedWordsState();
}

class _ManagementLinkedWordsState extends State<ManagementLinkedWords> {
  final _files = ManagementFileLinkSpans();
  final _web = ManagementWebLinkSpans();

  @override
  void dispose() {
    _web.dispose();
    _files.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    _files.begin(context, widget.links);
    return Text.rich(
      TextSpan(
        children: [
          ...widget.before,
          _web.span(
            context,
            widget.text,
            null,
            plain: (words) => _files.span(words, null),
          ),
        ],
      ),
      style: widget.style,
    );
  }
}

/// Opens the file [link] means, or lets the user choose where several can be
/// meant.
Future<void> openManagementFileLink(
  BuildContext context,
  ManagementFileLink link,
  Offset at,
) async {
  final access = ManagementFileScope.of(context, listen: false);
  if (access == null) return;
  final chosen = link.only ?? await _choose(context, link, at);
  if (chosen == null || !context.mounted) return;
  if (access.platform().openLinkedFile?.call(chosen, line: link.line) ??
      false) {
    ManagementFileScope.shown(context);
    return;
  }
  await openManagementFile(
    context,
    access,
    chosen.file,
    line: link.line,
    place: _place(chosen),
    fromLink: true,
  );
}

String? _place(ManagementLinkedFile file) {
  final place = managementPlaceText(
    project: file.project,
    worktree: file.worktree ?? '',
  );
  return place.isEmpty ? null : place;
}

Future<ManagementLinkedFile?> _choose(
  BuildContext context,
  ManagementFileLink link,
  Offset at,
) {
  final heading = managementText(
    context,
    link.near
        ? 'Several files have this name'
        : 'Found outside of this worktree',
  );
  Widget row(ManagementLinkedFile file) => Column(
    key: ValueKey('management-file-choice-${file.file.path ?? file.file.ref}'),
    mainAxisSize: MainAxisSize.min,
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(file.shown),
      if (_place(file) case final place?)
        Text(place, style: Theme.of(context).textTheme.bodySmall),
    ],
  );
  final note = Theme.of(context).textTheme.labelMedium;
  const rest = 'More files with this name are not listed.';
  if (MediaQuery.sizeOf(context).width < 600) {
    final locale = managementLocale(context);
    return showModalBottomSheet<ManagementLinkedFile>(
      context: context,
      isScrollControlled: true,
      showDragHandle: true,
      useSafeArea: true,
      builder: (context) => ManagementLocaleScope(
        locale: locale,
        child: ListView(
          shrinkWrap: true,
          children: [
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16),
              child: Text(heading, style: note),
            ),
            for (final file in link.files)
              ListTile(
                title: row(file),
                onTap: () => Navigator.of(context).pop(file),
              ),
            if (link.more)
              Padding(
                padding: const EdgeInsets.all(16),
                child: ManagementText(rest, style: note),
              ),
          ],
        ),
      ),
    );
  }
  final overlay = Overlay.of(context).context.findRenderObject()! as RenderBox;
  final place = overlay.globalToLocal(at);
  return showMenu<ManagementLinkedFile>(
    context: context,
    position: RelativeRect.fromLTRB(
      place.dx,
      place.dy,
      overlay.size.width - place.dx,
      overlay.size.height - place.dy,
    ),
    constraints: const BoxConstraints(minWidth: 240, maxWidth: 560),
    items: [
      PopupMenuItem(
        enabled: false,
        height: 32,
        child: Text(heading, style: note),
      ),
      for (final file in link.files)
        PopupMenuItem(value: file, child: row(file)),
      if (link.more)
        PopupMenuItem(
          enabled: false,
          child: Text(managementText(context, rest), style: note),
        ),
    ],
  );
}
