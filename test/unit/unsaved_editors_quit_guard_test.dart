import 'dart:async';

import 'package:alera/src/features/workbench/application/unsaved_editors_quit_guard.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'normal quit with no dirty Editor proceeds without prompt',
    () async {
      var prompts = 0;
      final result = await const UnsavedEditorsQuitGuard().confirm(
        tabIds: const ['editor-a'],
        isDirty: (_) => false,
        ask: (_) async {
          prompts++;
          return UnsavedEditorsChoice.cancel;
        },
        save: (_) async => fail('clean editor should not be saved'),
      );
      expect(result, isTrue);
      expect(prompts, 0);
    },
  );

  test('cancelling quit leaves a dirty editor untouched and app alive', () async {
    var saves = 0;
    final result = await const UnsavedEditorsQuitGuard().confirm(
      tabIds: const ['editor-a'],
      isDirty: (_) => true,
      ask: (ids) async {
        expect(ids, ['editor-a']);
        return UnsavedEditorsChoice.cancel;
      },
      save: (_) async => saves++,
    );
    expect(result, isFalse);
    expect(saves, 0);
  });

  test(
    'saving a dirty editor permits quit only after disk write completes',
    () async {
      final dirty = <String>{'editor-a'};
      final saveGate = Completer<void>();
      var saving = false;
      final quitting = const UnsavedEditorsQuitGuard().confirm(
        tabIds: const ['editor-a'],
        isDirty: dirty.contains,
        ask: (_) async => UnsavedEditorsChoice.save,
        save: (id) async {
          saving = true;
          await saveGate.future;
          dirty.remove(id);
        },
      );
      await Future<void>.delayed(Duration.zero);
      expect(saving, isTrue);
      saveGate.complete();
      expect(await quitting, isTrue);
      expect(dirty, isEmpty);
    },
  );

  test(
    'failed or incomplete save forbids closing the app with a dirty Editor',
    () async {
      final errors = <Object>[];
      final result = await const UnsavedEditorsQuitGuard().confirm(
        tabIds: const ['editor-a', 'editor-b'],
        isDirty: (id) => true,
        ask: (_) async => UnsavedEditorsChoice.save,
        save: (id) async {
          if (id == 'editor-a') throw StateError('write failed');
        },
        onSaveFailure: errors.add,
      );
      expect(result, isFalse);
      expect(errors, hasLength(1));
    },
  );

  test('saving without actually clearing dirty buffer forbids quit', () async {
    final errors = <Object>[];
    final result = await const UnsavedEditorsQuitGuard().confirm(
      tabIds: const ['editor-a'],
      isDirty: (_) => true,
      ask: (_) async => UnsavedEditorsChoice.save,
      save: (_) async {},
      onSaveFailure: errors.add,
    );
    expect(result, isFalse);
    expect(errors, hasLength(1));
  });

  test('giving up the edits quits without writing any file', () async {
    final result = await const UnsavedEditorsQuitGuard().confirm(
      tabIds: const ['editor-a'],
      isDirty: (_) => true,
      ask: (_) async => UnsavedEditorsChoice.discard,
      save: (_) async => fail('discarded editor should not be saved'),
    );
    expect(result, isTrue);
  });
}
