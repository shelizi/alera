part of 'workspace_tab_service_test.dart';

void _registerWorkspaceTabWebPreviewTests() {
  final file = WebPreviewTarget.file('site/index.html')!;
  final page = WebPreviewTarget.url('http://localhost:3000/')!;

  test('a preview that is open already is shown again', () async {
    final repository = _FakeWorkbenchRepository();
    final service = WorkspaceTabService(repository: repository);
    final first = await service.openOrCreateWebPreviewTab(
      workspaceId: 'workspace-1',
      target: file,
    );
    final again = await service.openOrCreateWebPreviewTab(
      workspaceId: 'workspace-1',
      target: WebPreviewTarget.file('site/index.html')!,
    );
    final other = await service.openOrCreateWebPreviewTab(
      workspaceId: 'workspace-1',
      target: page,
    );
    expect(first.kind, WorkspaceTabKind.webPreview);
    expect(first.title, 'index.html');
    expect(first.payload, {'source': 'file', 'value': 'site/index.html'});
    expect(again.id, first.id);
    expect(other.id, isNot(first.id));
    expect(repository.tabs, hasLength(2));
  });

  test('another address keeps the pin and a name of the user', () async {
    final repository = _FakeWorkbenchRepository()
      ..tabs.add(
        WorkspaceTabRecord(
          id: 'tab-1',
          workspaceId: 'workspace-1',
          kind: .webPreview,
          title: 'My Site',
          createdAt: .utc(2026),
          updatedAt: .utc(2026),
          payload: {
            ...file.payload,
            workspaceTabPinnedPayloadKey: true,
            workspaceTabManualTitlePayloadKey: true,
          },
        ),
      );
    final tab = await WorkspaceTabService(repository: repository)
        .retargetWebPreviewTab(tabId: 'tab-1', target: page);
    expect(tab.webPreviewTarget, page);
    expect(tab.title, 'My Site');
    expect(tab.isPinned, isTrue);
  });

  test('a preview follows its file, and a page stays', () async {
    final repository = _FakeWorkbenchRepository();
    final service = WorkspaceTabService(repository: repository);
    for (final target in [file, page]) {
      await service.openOrCreateWebPreviewTab(
        workspaceId: 'workspace-1',
        target: target,
      );
    }
    final moved = await service.updateFileTabPathsAfterMove(
      workspaceId: 'workspace-1',
      oldRelativePath: 'site',
      newRelativePath: 'docs/web',
    );
    expect(
      moved.updatedTabs.single.webPreviewTarget,
      WebPreviewTarget.file('docs/web/index.html'),
    );
    expect(moved.closedTabIds, isEmpty);
    expect(repository.tabs.map((tab) => tab.webPreviewTarget), contains(page));
  });
}
