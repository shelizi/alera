import 'package:alera_web/src/features/workbench/domain/text_editing.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

/// `[` and `]` mark the selection, `|` the cursor.
TextEditingValue _value(String marked) {
  final cursor = marked.indexOf('|');
  if (cursor >= 0) {
    return TextEditingValue(
      text: marked.replaceFirst('|', ''),
      selection: .collapsed(offset: cursor),
    );
  }
  final start = marked.indexOf('<');
  return TextEditingValue(
    text: marked.replaceAll(RegExp('[<>]'), ''),
    selection: TextSelection(
      baseOffset: start,
      extentOffset: marked.indexOf('>') - 1,
    ),
  );
}

String? _show(TextEditingValue? value) {
  if (value == null) return null;
  final TextSelection(:start, :end) = value.selection;
  final text = value.text;
  return start == end
      ? '${text.substring(0, start)}|${text.substring(start)}'
      : '${text.substring(0, start)}<${text.substring(start, end)}>'
            '${text.substring(end)}';
}

void main() {
  test('Tab inserts a step or indents the selected lines', () {
    expect(_show(TextEditing.indent(_value('a|b'), '  ')), 'a  |b');
    expect(
      _show(TextEditing.indent(_value('x\na<b\n\nc>d\ny'), '  ')),
      'x\n<  ab\n\n  cd>\ny',
    );
  });

  test('Shift and Tab take a step away', () {
    expect(_show(TextEditing.outdent(_value('    a|'), '  ')), '  a|');
    expect(_show(TextEditing.outdent(_value('\ta|'), '\t')), 'a|');
    expect(_show(TextEditing.outdent(_value(' |a'), '  ')), '|a');
    expect(
      _show(TextEditing.outdent(_value('<  a\nb\n>c'), '  ')),
      '<a\nb>\nc',
    );
  });

  test('Enter keeps the indentation and opens a block', () {
    expect(_show(TextEditing.newLine(_value('  a|b'), '  ')), '  a\n  |b');
    expect(_show(TextEditing.newLine(_value('  {|'), '  ')), '  {\n    |');
    expect(
      _show(TextEditing.newLine(_value('  {|}'), '  ')),
      '  {\n    |\n  }',
    );
  });

  test('comments go on and off again', () {
    final on = TextEditing.toggleComment(_value('<  a\n\n    b>'), '//');
    expect(_show(on), '<  // a\n\n  //   b>');
    expect(_show(TextEditing.toggleComment(on!, '//')), '<  a\n\n    b>');
    expect(TextEditing.toggleComment(_value('|a'), null), isNull);
    expect(TextEditing.commentMarker('lib/a.dart'), '//');
    expect(TextEditing.commentMarker('Dockerfile'), '#');
    expect(TextEditing.commentMarker('a.html'), isNull);
  });

  test('lines move with their cursor', () {
    expect(
      _show(TextEditing.moveLines(_value('a\nb|\nc'), up: true)),
      'b|\na\nc',
    );
    expect(
      _show(TextEditing.moveLines(_value('a\nb|\nc'), up: false)),
      'a\nc\nb|',
    );
    expect(TextEditing.moveLines(_value('a|\nb'), up: true), isNull);
    expect(TextEditing.moveLines(_value('a\nb|'), up: false), isNull);
  });
}
