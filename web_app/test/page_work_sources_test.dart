import 'package:alera_web/src/app/page_state.dart';
import 'package:alera_web/src/features/management/application/management_access.dart';
import 'package:alera_web/src/features/version/application/page_work.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/workspace_git_actions.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  late ProviderContainer container;
  late PageWork work;

  setUp(() {
    container = ProviderContainer();
    work = container.read(pageWorkProvider);
  });
  tearDown(() => container.dispose());

  test('unsaved edits hold an update back and come back after one', () {
    final drafts = container.read(documentDraftsProvider.notifier);
    const key = (runtimeId: 'host', workspaceId: 'workspace', path: 'a.txt');
    drafts.put(key, DocumentDraft.empty('sha'));
    expect(work.busy, isFalse);
    drafts.edit(key, 'text');
    expect(work.busy, isTrue);
    expect(work.wouldLose, isFalse);
  });

  test('a commit message being written holds an update back', () {
    final provider = commitMessageProvider('host', 'workspace');
    container.listen(provider, (_, _) {});
    expect(work.busy, isFalse);
    container.read(provider.notifier).write('fix: it');
    expect(work.busy, isTrue);
    expect(work.wouldLose, isFalse);
  });

  test('a reload keeps the drafts of every Host that was used', () {
    final first = container.read(managementDraftsProvider('one'));
    first.bots.saveDraft('chat', 'kept');
    container.read(managementDraftsProvider('two')).bots.roomDraft = 'too';
    work.keepForReload();
    final store = container.read(pageStateStoreProvider);
    expect(store.read('messages/one'), {
      'room': '',
      'chats': {'chat': 'kept'},
    });
    expect(store.read('messages/two'), {
      'room': 'too',
      'chats': <String, String>{},
    });
  });

  test('unsent chat text waits, and unsent attachments would be lost', () {
    final drafts = container.read(managementDraftsProvider('host'));
    expect(work.busy, isFalse);
    drafts.bots.saveDraft('chat', 'half a thought');
    expect(work.busy, isTrue);
    expect(work.wouldLose, isFalse);
    drafts.bots.saveDraft('chat', '');
    expect(work.busy, isFalse);

    drafts.bots.roomDraft = 'hello';
    expect(work.busy, isTrue);
    drafts.bots.roomDraft = '';

    drafts.bots.roomChoices('message', 1).chosen.first.add(0);
    expect(work.wouldLose, isTrue);
    drafts.bots.forgetRoomChoices('message');
    expect(work.busy, isFalse);
  });
}
