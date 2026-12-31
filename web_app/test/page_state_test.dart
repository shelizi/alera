import 'dart:convert';

import 'package:alera_web/src/app/page_state.dart';
import 'package:alera_web/src/features/management/application/management_access.dart';
import 'package:alera_web/src/features/management/application/open_chats.dart';
import 'package:alera_web/src/features/version/application/page_work.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_session.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/application/workbench_panes.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/application/workspace_git_actions.dart';
import 'package:alera_web/src/features/workbench/domain/pane_layout.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

/// Keeps text, as a browser does.
class _Tab implements PageStateStore {
  final values = <String, String>{};

  @override
  bool keep(String key, Object value) {
    write(key, value);
    return true;
  }

  @override
  Object? read(String key) => switch (values[key]) {
    final saved? => jsonDecode(saved),
    null => null,
  };

  @override
  void write(String key, Object? value) =>
      value == null ? values.remove(key) : values[key] = jsonEncode(value);

  @override
  void clear() => values.clear();
}

class _Places implements WorkbenchPlaceStore {
  String? saved;
  @override
  String? read() => saved;
  @override
  void write(String? place) => saved = place;
}

void main() {
  late _Tab tab;
  late _Places places;
  setUp(() {
    tab = _Tab();
    places = _Places();
  });

  /// A page load: a new container over what the last one left.
  ProviderContainer load() {
    final container = ProviderContainer(
      overrides: [
        pageStateStoreProvider.overrideWithValue(tab),
        workbenchPlaceStoreProvider.overrideWithValue(places),
      ],
    );
    addTearDown(container.dispose);
    return container;
  }

  test('a reload goes on where someone was in the chats', () async {
    final before = load().read(managementDraftsProvider('host'));
    await before.places.ready;
    before.room.places.setRoom('|', (id: 'm20', bottom: 14));
    await before.places.save();
    final after = load().read(managementDraftsProvider('host'));
    await after.places.ready;
    expect(after.room.places.room('|'), (id: 'm20', bottom: 14.0));
    expect(after.bots.places.room('|'), isNull);
  });

  test('a reload brings back the splits and the tabs in them', () async {
    const file = WorkbenchItem.document(.new(path: 'a.dart', area: .staged));
    const a = WorkbenchItem.terminal('a');
    const b = WorkbenchItem.terminal('b');
    final panes = workbenchPanesProvider('host', 'workspace');
    final before = load();
    before.read(workbenchPlaceControllerProvider.notifier)
      ..openHost('host')
      ..openWorkspace('workspace')
      ..openTerminal('workspace', 'a')
      ..openDocument('workspace', file.document!);
    before.read(panes.notifier)
      ..put(b, side: .right, items: [a, b, file])
      ..resize(2, 0.3);
    await before.pump();
    final old = before.read(panes);
    expect(old.isSplit, isTrue);

    final after = load();
    final layout = after.read(panes);
    expect(jsonEncode(layout.toJson()), jsonEncode(old.toJson()));
    expect((layout.root as PaneSplit).fraction, 0.3);
    expect((layout.paneOf(b), layout.paneOf(file)), (1, 0));
    expect(layout.shownIn(layout.focused), b);
    // Another workspace has splits of its own.
    expect(
      after.read(workbenchPanesProvider('host', 'other')).isSplit,
      isFalse,
    );
  });

  test('a reload stays in the open chat and keeps what was written', () async {
    final before = load();
    before.read(openChatsProvider('host').notifier)
      ..open(OpenChats.roomId)
      ..open('chat');
    before.read(managementDraftsProvider('host')).bots
      ..roomDraft = 'to all'
      ..saveDraft('chat', 'to one');
    before.read(pageWorkProvider).keepForReload();
    await before.pump();

    final after = load();
    expect(after.read(currentWorkbenchViewProvider), WorkbenchView.chats);
    final chats = after.read(openChatsProvider('host'));
    expect(chats.visited, [OpenChats.roomId, 'chat']);
    expect(chats.chat, 'chat');
    final drafts = after.read(managementDraftsProvider('host'));
    expect(drafts.room.roomDraft, 'to all');
    expect(drafts.bots.draft('chat'), 'to one');
  });

  test('a reload keeps unsaved edits and the commit message', () async {
    const key = (runtimeId: 'host', workspaceId: 'workspace', path: 'a.txt');
    final commit = commitMessageProvider('host', 'workspace');
    final before = load();
    before.read(commit.notifier).write('fix: it');
    before.read(sidebarSessionProvider('host').notifier)
      ..search('web')
      ..toggleBucket('archived');
    final drafts = before.read(documentDraftsProvider.notifier)
      ..put(
        key,
        const DocumentDraft(
          original: 'old\n',
          originalSha256: 'sha',
          format: .new(lineBreak: '\r\n', byteOrderMark: true),
          text: 'new\n',
        ),
      )
      ..put((
        runtimeId: 'host',
        workspaceId: 'workspace',
        path: 'untouched.txt',
      ), .empty('sha'))
      ..keepForReload();
    await before.pump();

    final after = load();
    expect(after.read(commit), 'fix: it');
    final sidebar = after.read(sidebarSessionProvider('host'));
    expect(
      (sidebar.query, sidebar.expandedBuckets.single),
      ('web', 'archived'),
    );
    final kept = after.read(documentDraftsProvider);
    expect(kept.keys, [key]);
    expect(kept[key]!.modified, isTrue);
    expect(kept[key]!.format.encode(kept[key]!.text), '\uFEFFnew\r\n');
    // Nothing comes back once it was saved or discarded.
    drafts
      ..discard(key)
      ..keepForReload();
    expect(load().read(documentDraftsProvider), isEmpty);
  });

  test('damaged records count as nothing', () {
    tab.values.addAll({
      'view': '"gone"',
      'panes/host/workspace': '{"root":1}',
      'chats/host': '[]',
      'drafts': '{}',
    });
    final after = load();
    expect(after.read(currentWorkbenchViewProvider), WorkbenchView.workspace);
    expect(
      after.read(workbenchPanesProvider('host', 'workspace')).isSplit,
      isFalse,
    );
    expect(after.read(openChatsProvider('host')).visited, isEmpty);
    expect(after.read(documentDraftsProvider), isEmpty);
  });
}
