import 'package:alera_management_ui/src/management_room_draft.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

ManagementRoomDraft _tagged(String before, String after) {
  final draft = ManagementRoomDraft();
  _write(draft, '$before@fi$after', before.length + 3);
  draft.address('Fix Bot', start: before.length);
  return draft;
}

void _write(ManagementRoomDraft draft, String text, int caret) =>
    draft.value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: caret),
    );

void main() {
  test('a name takes the place of what was written of it', () {
    final draft = _tagged('Ask ', '');
    expect(draft.text, 'Ask @Fix Bot ');
    expect(draft.tag, '@Fix Bot');
    expect(draft.selection.baseOffset, 13);
    expect(draft.untagged, 'Ask ');
  });

  test('a tag in front is no part of the words, one in a sentence is', () {
    final front = _tagged('', ' /review');
    expect(front.words.text, '/review');
    front.words = const TextEditingValue(
      text: '/review all',
      selection: TextSelection.collapsed(offset: 11),
    );
    expect(front.text, '@Fix Bot /review all');
    expect(front.selection.baseOffset, 20);
    expect(front.tag, '@Fix Bot');
    expect(_tagged('Ask ', ' now').words.text, 'Ask @Fix Bot now');
  });

  test('writing around a tag keeps it', () {
    final draft = _tagged('', '');
    _write(draft, '@Fix Bot now', 12);
    _write(draft, '@@Fix Bot now', 1);
    _write(draft, 'Hi @Fix Bot now', 3);
    expect(draft.tag, '@Fix Bot');
    expect(draft.takeLost(), isFalse);
    expect(draft.words.text, 'Hi @Fix Bot now');
  });

  test('deleting one letter of a tag takes all of it', () {
    final draft = _tagged('Ask ', ' now');
    _write(draft, 'Ask @Fix Bo now', 11);
    expect(draft.text, 'Ask  now');
    expect(draft.selection.baseOffset, 4);
    expect(draft.tag, isNull);
    expect(draft.takeLost(), isTrue);
    expect(draft.takeLost(), isFalse);

    final first = _tagged('', ' now');
    _write(first, 'Fix Bot now', 0);
    expect(first.text, ' now');
    final middle = _tagged('Ask ', ' now');
    _write(middle, 'Ask @FixBot now', 8);
    expect(middle.text, 'Ask  now');
  });

  test('text put in place of everything stays whole', () {
    final draft = _tagged('', ' now');
    draft.selection = TextSelection(
      baseOffset: 0,
      extentOffset: draft.text.length,
    );
    _write(draft, '@Fixing it', 10);
    expect(draft.text, '@Fixing it');
    expect(draft.tag, isNull);
    expect(draft.takeLost(), isTrue);
  });

  test('another name replaces the first', () {
    final draft = _tagged('', '');
    _write(draft, '@Fix Bot look @sc', 17);
    draft.address('Scout', start: 14);
    expect(draft.text, 'look @Scout ');
    expect(draft.tag, '@Scout');
    expect(draft.selection.baseOffset, 12);
    draft.unaddress();
    expect(draft.text, 'look ');
    expect(draft.takeLost(), isFalse);
  });

  test('an answer is addressed in front and the caret stays', () {
    final draft = ManagementRoomDraft();
    _write(draft, 'Not yet', 3);
    draft.address('Scout');
    expect(draft.text, '@Scout Not yet');
    expect(draft.selection.baseOffset, 10);
  });

  group('several names', () {
    // "@Fix Bot @Ann now"
    ManagementRoomDraft both() {
      final draft = _tagged('', '');
      _write(draft, '@Fix Bot @a', 11);
      draft.address('Ann', start: 9, added: true);
      _write(draft, '@Fix Bot @Ann now', 17);
      return draft;
    }

    test('stay beside each other and only address the message', () {
      final draft = both();
      expect(draft.tags, ['@Fix Bot', '@Ann']);
      expect(draft.words.text, 'now');
      expect(draft.untagged, 'now');
      draft.words = const TextEditingValue(text: 'later');
      expect(draft.text, '@Fix Bot @Ann later');
      expect(draft.tags, ['@Fix Bot', '@Ann']);
      draft.unaddress();
      expect(draft.text, 'later');
    });

    test('all stay in the words when one is part of the sentence', () {
      final draft = _tagged('', '');
      _write(draft, '@Fix Bot tests, @a', 18);
      draft.address('Ann', start: 16, added: true);
      expect(draft.words.text, '@Fix Bot tests, @Ann ');
      expect(draft.untagged, 'tests, ');
    });

    test('a change in one takes only that one', () {
      final first = both();
      _write(first, '@Fix ot @Ann now', 5);
      expect(first.takeLost(), isTrue);
      expect(first.text, ' @Ann now');
      expect(first.tags, ['@Ann']);
      final second = both();
      _write(second, '@Fix Bot @An now', 12);
      expect(second.tags, ['@Fix Bot']);
      expect(second.text, '@Fix Bot  now');
      final across = both();
      _write(across, '@Fixnn now', 4);
      expect(across.tags, isEmpty);
      expect(across.text, ' now');
    });

    test('another name without that takes the place of all', () {
      final draft = both();
      draft.address('Lead');
      expect(draft.text, '@Lead now');
      expect(draft.tags, ['@Lead']);
      draft.address('Ann', added: true);
      expect(draft.text, '@Lead @Ann now');
      expect(draft.tags, ['@Lead', '@Ann']);
    });
  });
}
