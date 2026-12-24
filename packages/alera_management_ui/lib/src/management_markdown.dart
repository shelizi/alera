import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:markdown/markdown.dart' as md;

import 'management_localizations.dart';
import 'management_code_highlight.dart';

/// Renders Agent-provided Markdown as local text and widgets only.
/// No HTML execution, remote images, URL navigation or automatic commands.
class ManagementMarkdown extends StatefulWidget {
  const ManagementMarkdown({super.key, required this.source});
  final String source;

  @override
  State<ManagementMarkdown> createState() => _ManagementMarkdownState();
}

class _ManagementMarkdownState extends State<ManagementMarkdown> {
  List<md.Node>? _nodes;
  final _codeSpans = <(String, String, Brightness), TextSpan?>{};
  final _usedCodeSpans = <(String, String, Brightness)>{};
  int _codeBlocks = 0;
  int _codeUnits = 0;

  void _parse() {
    if (widget.source.length > 65536) {
      _nodes = null;
      return;
    }
    try {
      _nodes = md.Document(
        extensionSet: md.ExtensionSet.gitHubFlavored,
        encodeHtml: false,
      ).parseLines(widget.source.split('\n'));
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
  }

  TextSpan _inline(md.Node node, TextStyle style, int depth) {
    if (depth >= 24 || node is! md.Element) {
      return TextSpan(text: node.textContent, style: style);
    }
    final colors = Theme.of(context).colorScheme;
    final next = switch (node.tag) {
      'strong' => style.copyWith(fontWeight: FontWeight.w600),
      'em' => style.copyWith(fontStyle: FontStyle.italic),
      'del' => style.copyWith(decoration: TextDecoration.lineThrough),
      'code' => style.copyWith(
        fontFamily: 'monospace',
        backgroundColor: colors.surfaceContainerHighest,
      ),
      'a' => style.copyWith(
        color: colors.primary,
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
    return TextSpan(
      style: next,
      children: [
        for (final child in node.children ?? const <md.Node>[])
          _inline(child, next, depth + 1),
        if (node.tag == 'a' && (node.attributes['href'] ?? '').isNotEmpty)
          TextSpan(
            text: ' (${node.attributes['href']})',
            style: style.copyWith(color: colors.onSurfaceVariant),
          ),
      ],
    );
  }

  Widget _paragraph(md.Node node, {TextStyle? style}) {
    final base =
        style ?? Theme.of(context).textTheme.bodyMedium ?? const TextStyle();
    return SelectableText.rich(_inline(node, base, 0));
  }

  Widget _code(md.Element node) {
    final code = node.children?.firstOrNull;
    final raw = code?.textContent ?? node.textContent;
    final language = code is md.Element
        ? (code.attributes['class'] ?? '').replaceFirst('language-', '')
        : '';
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
    return Container(
      clipBehavior: Clip.antiAlias,
      decoration: BoxDecoration(
        color: colors.surfaceContainerHighest,
        borderRadius: BorderRadius.circular(8),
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
                  child: Text(
                    language.isEmpty
                        ? managementText(context, 'Code')
                        : language,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.labelSmall,
                  ),
                ),
                IconButton(
                  tooltip: managementText(context, 'Copy code'),
                  icon: const Icon(Icons.copy_outlined, size: 16),
                  onPressed: () =>
                      unawaited(Clipboard.setData(ClipboardData(text: raw))),
                ),
              ],
            ),
          ),
          const Divider(height: 1),
          ColoredBox(
            color: base.backgroundColor!,
            child: SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              padding: const EdgeInsets.all(10),
              child: syntax == null
                  ? SelectableText(raw, style: base)
                  : SelectableText.rich(syntax, style: base),
            ),
          ),
        ],
      ),
    );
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
        padding: const EdgeInsets.only(left: 10),
        decoration: BoxDecoration(
          border: Border(left: BorderSide(color: colors.outline, width: 3)),
        ),
        child: _blocks(children, depth + 1),
      );
    }
    if (node.tag == 'ul' || node.tag == 'ol') {
      final start = int.tryParse(node.attributes['start'] ?? '') ?? 1;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          for (var i = 0; i < children.length; i++)
            Padding(
              padding: const EdgeInsets.only(bottom: 4),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(node.tag == 'ol' ? '${start + i}. ' : '• '),
                  Expanded(child: _block(children[i], depth + 1)),
                ],
              ),
            ),
        ],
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
      return _blocks(grouped, depth + 1);
    }
    final heading = RegExp(r'^h[1-6]$').hasMatch(node.tag);
    return _paragraph(
      node,
      style: heading
          ? (Theme.of(context).textTheme.titleSmall ?? const TextStyle())
                .copyWith(fontWeight: FontWeight.w600)
          : null,
    );
  }

  Widget _blocks(List<md.Node> nodes, int depth) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      for (final node in nodes)
        Padding(
          padding: const EdgeInsets.only(bottom: 6),
          child: _block(node, depth),
        ),
    ],
  );

  @override
  Widget build(BuildContext context) {
    _codeBlocks = 0;
    _codeUnits = 0;
    _usedCodeSpans.clear();
    final nodes = _nodes;
    final result = nodes == null || nodes.isEmpty
        ? SelectableText(widget.source)
        : _blocks(nodes, 0);
    // Preserve unchanged fences across streaming, theme/locale changes and
    // ordinary rebuilds, while dropping old source versions.
    _codeSpans.removeWhere((key, _) => !_usedCodeSpans.contains(key));
    return result;
  }
}
