import 'dart:convert';
import 'dart:io';

import 'package:alera_management_ui/src/management_markdown_parser.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:markdown/markdown.dart' as md;

const _tags = <String, String>{'strong': 'b', 'em': 'i', 'del': 's'};

/// The words of the nodes, with the styles the GPUI app must show too.
String _shown(List<md.Node> nodes, [String styles = '']) {
  final lines = <String>[];
  var line = '';
  for (final node in nodes) {
    if (node is! md.Element) {
      final text = node.textContent;
      line += styles.isEmpty ? text : '<$styles>$text</$styles>';
    } else if (const <String>{'p', 'li', 'ul', 'pre'}.contains(node.tag)) {
      lines.add(_shown(node.children ?? const [], styles).trimRight());
    } else {
      final tag = _tags[node.tag] ?? '';
      final inner = (styles.split('')..add(tag)).join();
      final ordered = ['b', 'i', 's'].where(inner.contains).join();
      line += _shown(node.children ?? const [], ordered);
    }
  }
  if (line.isNotEmpty) lines.add(line);
  return lines.join('\n');
}

void main() {
  test('stars beside Chinese words and signs are read as GPUI does', () {
    final cases = jsonDecode(
      File('test/fixtures/cjk_emphasis.json').readAsStringSync(),
    ) as List<Object?>;
    for (final case_ in cases.cast<Map<String, Object?>>()) {
      final source = case_['source']! as String;
      expect(
        _shown(parseManagementMarkdown(source)),
        case_['shown'],
        reason: source,
      );
    }
  });
}
