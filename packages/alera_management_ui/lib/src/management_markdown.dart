import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_shared/chat_card_words.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:markdown/markdown.dart' as md;

import 'management_card_view.dart';
import 'management_cards.dart';
import 'management_colors.dart';
import 'management_diagram_fences.dart';
import 'management_diagram_view.dart';
import 'management_diagrams.dart';
import 'management_file_links.dart';
import 'management_localizations.dart';
import 'management_markdown_parser.dart';
import 'management_code_highlight.dart';
import 'management_message_links.dart';
import 'management_selection.dart';
import 'management_transcript_line.dart';
import 'management_web_links.dart';

/// Renders Agent-provided Markdown as local text and widgets only.
/// No HTML execution, remote images, URL navigation or automatic commands.
/// Only a link to a message of the group chat and the name of a file that the
/// Host found can be opened, and a web page where [ManagementWebLinks] offers
/// it.
class ManagementMarkdown extends StatefulWidget {
  const ManagementMarkdown({
    super.key,
    required this.source,
    this.mouseOnly = false,
    this.citations = const {},
    this.files = const [],
  });
  final String source;

  /// What the Host knows about the messages it links to.
  final Map<String, ManagementRoomCitation> citations;

  /// Names in the words that lead to a file.
  final List<ManagementFileLink> files;

  /// See [ManagementSelection.mouseOnly].
  final bool mouseOnly;

  @override
  State<ManagementMarkdown> createState() => _ManagementMarkdownState();
}

class _ManagementMarkdownState extends State<ManagementMarkdown> {
  List<md.Node>? _nodes;
  final _codeSpans = <(String, String, Brightness), TextSpan?>{};
  final _usedCodeSpans = <(String, String, Brightness)>{};

  /// Kept while nothing changes, because reading a long message again is most
  /// of the work of drawing a chat.
  Widget? _built;
  int _codeBlocks = 0;
  int _codeUnits = 0;
  int _diagrams = 0;
  int _cards = 0;

  final _links = <String, TapGestureRecognizer>{};

  /// Null where nothing can open it.
  TapGestureRecognizer? _opens(String id) =>
      ManagementMessageLinks.offeredTo(context)
      ? _links.putIfAbsent(
          id,
          () =>
              TapGestureRecognizer()
                ..onTap = () => ManagementMessageLinks.open(context, id),
        )
      : null;

  final _web = ManagementWebLinkSpans();
  final _files = ManagementFileLinkSpans();

  @override
  void dispose() {
    _files.dispose();
    _web.dispose();
    for (final link in _links.values) {
      link.dispose();
    }
    super.dispose();
  }

  void _parse() {
    if (widget.source.length > 65536) {
      _nodes = null;
      return;
    }
    try {
      _nodes = parseManagementMarkdown(widget.source);
    } catch (_) {
      _nodes = null;
    }
  }

  @override
  void initState() {
    super.initState();
    _parse();
  }

  @override
  void didUpdateWidget(covariant ManagementMarkdown oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.source != oldWidget.source) _parse();
    if (widget.source != oldWidget.source ||
        widget.mouseOnly != oldWidget.mouseOnly ||
        !mapEquals(widget.citations, oldWidget.citations) ||
        !listEquals(widget.files, oldWidget.files)) {
      _built = null;
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _built = null;
  }

  /// Words on a ground of their own, so they look like something to open, and
  /// whether the message they lead to waits for the user.
  TextSpan _citation(String id, String words, TextStyle style) {
    final cited = widget.citations[id];
    final opens = _opens(id);
    final gone = cited?.state == ManagementRoomCitationState.gone;
    final muted = Theme.of(context).colorScheme.onSurfaceVariant;
    final color = gone ? muted : ManagementColors.link;
    final said = [
      ?cited?.author,
      if (cited != null) chatCardWords(cited.text).trim().split('\n').first,
    ].where((part) => part.isNotEmpty).join(': ');
    final label = words.isNotEmpty
        ? words
        : said.isNotEmpty
        ? said
        : managementText(context, 'Message');
    final state = managementCitationState(cited?.state);
    TextSpan part(String text, TextStyle style) => TextSpan(
      text: text,
      style: style,
      recognizer: opens,
      mouseCursor: opens == null ? null : SystemMouseCursors.click,
    );
    return TextSpan(
      children: [
        part(
          label,
          opens == null
              ? style
              : style.copyWith(
                  color: color,
                  backgroundColor: color.withValues(alpha: 0.14),
                  decoration: TextDecoration.underline,
                  decorationColor: color,
                ),
        ),
        if (state case (final text, final tint)?)
          part(
            ' (${managementText(context, text)})',
            style.copyWith(color: tint ?? muted),
          ),
      ],
    );
  }

  TextSpan _inline(md.Node node, TextStyle style, int depth) {
    if (depth >= 24 || node is! md.Element) {
      return _files.span(node.textContent, style);
    }
    final colors = Theme.of(context).colorScheme;
    final href = node.tag == 'a' ? node.attributes['href'] ?? '' : '';
    if (managementLinkedMessage(href) case final id?) {
      return _citation(id, node.textContent.trim(), style);
    }
    final next = switch (node.tag) {
      'strong' => style.copyWith(fontWeight: FontWeight.w600),
      'em' => style.copyWith(fontStyle: FontStyle.italic),
      'del' => style.copyWith(decoration: TextDecoration.lineThrough),
      'code' => style.copyWith(
        fontFamily: 'JetBrains Mono',
        backgroundColor: ManagementColors.code(colors),
      ),
      'a' => style.copyWith(
        color: ManagementColors.link,
        decoration: TextDecoration.underline,
      ),
      _ => style,
    };
    if (node.tag == 'br') return const TextSpan(text: '\n');
    if (node.tag == 'img') {
      return TextSpan(
        text:
            '[${managementText(context, 'Image')}: ${node.attributes['alt'] ?? ''}]',
        style: next,
      );
    }
    if (node.tag == 'input') {
      return TextSpan(
        text: node.attributes.containsKey('checked') ? '☑ ' : '☐ ',
        style: next,
      );
    }
    final label = node.textContent;
    final browses = label.isEmpty ? null : _web.tap(context, href);
    return TextSpan(
      style: next,
      children: [
        if (browses != null)
          TextSpan(
            text: label,
            recognizer: browses,
            mouseCursor: SystemMouseCursors.click,
          )
        else
          for (final child in node.children ?? const <md.Node>[])
            _inline(child, next, depth + 1),
        // Words that differ from the target could hide where it leads.
        if (href.isNotEmpty && !managementNamesTarget(label, href))
          _files.span(
            ' ($href)',
            style.copyWith(color: colors.onSurfaceVariant),
          ),
      ],
    );
  }

  Widget _paragraph(md.Node node, {TextStyle? style}) {
    final base = style ?? managementBody(context);
    return Text.rich(_inline(node, base, 0));
  }

  Widget _code(md.Element node) {
    final code = node.children?.firstOrNull;
    final text = code?.textContent ?? node.textContent;
    // The parser ends every block with a line break of its own.
    final raw = text.endsWith('\n') ? text.substring(0, text.length - 1) : text;
    final language = code is md.Element
        ? (code.attributes['class'] ?? '').replaceFirst('language-', '')
        : '';
    if (_card(language, raw) case final card?) {
      return ManagementCardView(card: card, source: raw);
    }
    final colors = Theme.of(context).colorScheme;
    final brightness = Theme.of(context).brightness;
    final base = managementCodeBase(brightness);
    TextSpan? syntax;
    if (_codeBlocks < managementCodeMaxBlocks &&
        raw.length <= managementCodeMaxUnits &&
        _codeUnits + raw.length <= managementCodeMessageBudget) {
      _codeBlocks++;
      _codeUnits += raw.length;
      final key = (language, raw, brightness);
      _usedCodeSpans.add(key);
      syntax = _codeSpans.putIfAbsent(
        key,
        () => highlightManagementCode(raw, language, brightness),
      );
    }
    final shown = SingleChildScrollView(
      scrollDirection: Axis.horizontal,
      padding: const EdgeInsets.fromLTRB(10, 2, 10, 10),
      child: syntax == null
          ? Text(raw, style: base)
          : Text.rich(syntax, style: base),
    );
    final diagrams = _drawn(language, raw);
    return Container(
      clipBehavior: Clip.antiAlias,
      decoration: BoxDecoration(
        color: colors.surfaceContainerHighest,
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: colors.outlineVariant),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.only(left: 10, right: 4),
            child: Row(
              children: [
                Expanded(
                  // Not a part of the message.
                  child: SelectionContainer.disabled(
                    child: Text(
                      language.isEmpty
                          ? managementText(context, 'Code')
                          : language,
                      overflow: TextOverflow.ellipsis,
                      style: Theme.of(context).textTheme.labelSmall,
                    ),
                  ),
                ),
                IconButton(
                  tooltip: managementText(context, 'Copy code'),
                  icon: const Icon(Icons.copy_outlined, size: 14),
                  padding: EdgeInsets.zero,
                  constraints: const BoxConstraints.tightFor(
                    width: 28,
                    height: 28,
                  ),
                  style: IconButton.styleFrom(
                    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                  ),
                  onPressed: () =>
                      unawaited(Clipboard.setData(ClipboardData(text: text))),
                ),
              ],
            ),
          ),
          if (diagrams == null)
            shown
          else
            ManagementDiagramBody(store: diagrams, source: raw, code: shown),
        ],
      ),
    );
  }

  /// The card of a finished block, or null when it stays text.
  ManagementCardBlock? _card(String language, String raw) {
    if (language.toLowerCase() != managementCardLanguage ||
        managementStillWriting(widget.source, raw) ||
        _cards >= managementCardsPerMessage) {
      return null;
    }
    _cards++;
    return readManagementCard(raw);
  }

  /// Where the picture of a block comes from, or null when it stays text.
  ManagementDiagramStore? _drawn(String language, String raw) {
    if (!managementDiagramLanguages.contains(language.toLowerCase()) ||
        managementStillWriting(widget.source, raw) ||
        _diagrams >= managementDiagramsPerMessage) {
      return null;
    }
    final store = ManagementDiagrams.of(context);
    if (store != null) _diagrams++;
    return store;
  }

  Widget _table(md.Element node) {
    final rows = <md.Element>[];
    for (final section in node.children ?? const <md.Node>[]) {
      if (section is! md.Element) continue;
      if (section.tag == 'tr') {
        rows.add(section);
      } else {
        rows.addAll(
          (section.children ?? const <md.Node>[]).whereType<md.Element>().where(
            (e) => e.tag == 'tr',
          ),
        );
      }
    }
    final columns = rows.fold<int>(
      0,
      (count, row) =>
          (row.children?.length ?? 0) > count ? row.children!.length : count,
    );
    if (columns == 0 || columns > 32) return _paragraph(node);
    final colors = Theme.of(context).colorScheme;
    return SingleChildScrollView(
      scrollDirection: Axis.horizontal,
      child: SizedBox(
        width: columns * 160.0,
        child: ManagementJoinedText(
          join: ManagementTextJoin.table,
          child: Table(
            defaultColumnWidth: const FixedColumnWidth(160),
            border: TableBorder.all(color: colors.outlineVariant),
            children: [
              for (final row in rows)
                TableRow(
                  children: [
                    for (var column = 0; column < columns; column++)
                      Padding(
                        padding: const EdgeInsets.all(6),
                        child: column < (row.children?.length ?? 0)
                            ? _paragraph(
                                row.children![column],
                                style:
                                    (Theme.of(context).textTheme.bodySmall ??
                                            const TextStyle())
                                        .copyWith(
                                          fontWeight:
                                              row.children![column]
                                                      is md.Element &&
                                                  (row.children![column]
                                                              as md.Element)
                                                          .tag ==
                                                      'th'
                                              ? FontWeight.w600
                                              : FontWeight.normal,
                                        ),
                              )
                            : const SizedBox.shrink(),
                      ),
                  ],
                ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _block(md.Node node, int depth) {
    if (depth >= 24 || node is! md.Element) return _paragraph(node);
    final children = node.children ?? const <md.Node>[];
    final colors = Theme.of(context).colorScheme;
    if (node.tag == 'pre') return _code(node);
    if (node.tag == 'table') return _table(node);
    if (node.tag == 'hr') return const Divider();
    if (node.tag == 'blockquote') {
      return Container(
        padding: const EdgeInsets.only(left: 12),
        decoration: BoxDecoration(
          border: Border(left: BorderSide(color: colors.outline, width: 2)),
        ),
        child: _blocks(children, depth + 1),
      );
    }
    if (node.tag == 'ul' || node.tag == 'ol') {
      final start = int.tryParse(node.attributes['start'] ?? '') ?? 1;
      return ManagementJoinedText(
        join: ManagementTextJoin.lines,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            for (var i = 0; i < children.length; i++)
              Padding(
                padding: EdgeInsets.only(top: i == 0 ? 0 : 3),
                child: ManagementJoinedText(
                  join: ManagementTextJoin.item,
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      // Grows for a number that needs more room.
                      Container(
                        constraints: const BoxConstraints(minWidth: 20),
                        padding: const EdgeInsets.only(right: 6),
                        child: Text(
                          node.tag == 'ol' ? '${start + i}.' : '•',
                          style: managementBody(context)
                              .copyWith(color: colors.onSurfaceVariant),
                        ),
                      ),
                      Expanded(child: _block(children[i], depth + 1)),
                    ],
                  ),
                ),
              ),
          ],
        ),
      );
    }
    if (node.tag == 'li') {
      // Tight Markdown lists contain mixed inline nodes directly, unlike
      // loose lists with paragraph elements. Keep these nodes on one line.
      final grouped = <md.Node>[];
      var inlines = <md.Node>[];
      void flush() {
        if (inlines.isNotEmpty) {
          grouped.add(md.Element('p', inlines));
          inlines = [];
        }
      }

      for (final child in children) {
        if (child is md.Element &&
            const {
              'p',
              'ul',
              'ol',
              'blockquote',
              'pre',
              'table',
              'hr',
            }.contains(child.tag)) {
          flush();
          grouped.add(child);
        } else {
          inlines.add(child);
        }
      }
      flush();
      return _blocks(grouped, depth + 1, join: ManagementTextJoin.lines);
    }
    final base = managementBody(context);
    final size = switch (node.tag) {
      'h1' => 1.286,
      'h2' => 1.143,
      'h3' => 1.071,
      'h4' || 'h5' || 'h6' => 1.0,
      _ => null,
    };
    return _paragraph(
      node,
      style: size == null
          ? null
          : base.copyWith(
              fontSize: (base.fontSize ?? 13) * size,
              fontWeight: FontWeight.w600,
            ),
    );
  }

  Widget _blocks(
    List<md.Node> nodes,
    int depth, {
    ManagementTextJoin join = ManagementTextJoin.paragraphs,
  }) => ManagementJoinedText(
    join: join,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        for (final (index, node) in nodes.indexed)
          Padding(
            padding: EdgeInsets.only(top: index == 0 ? 0 : 10),
            child: _block(node, depth),
          ),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) => _built ??= _content();

  Widget _content() {
    _codeBlocks = 0;
    _codeUnits = 0;
    _diagrams = 0;
    _cards = 0;
    _usedCodeSpans.clear();
    _files.begin(context, widget.files);
    final nodes = _nodes;
    final result = nodes == null || nodes.isEmpty
        ? Text.rich(
            _web.span(
              context,
              widget.source,
              managementBody(context),
              plain: (words) => _files.span(words, null),
            ),
          )
        : _blocks(nodes, 0);
    // Preserve unchanged fences across streaming, theme/locale changes and
    // ordinary rebuilds, while dropping old source versions.
    _codeSpans.removeWhere((key, _) => !_usedCodeSpans.contains(key));
    return ManagementSelection(mouseOnly: widget.mouseOnly, child: result);
  }
}
