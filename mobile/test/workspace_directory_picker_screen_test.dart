import 'dart:async';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_browse_cache.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_directory_picker_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

class _FolderClient implements MobileRuntimeClient {
  final List<String> loadedFolders = <String>[];
  bool createEnabled = false;
  final createdFolders = <String>[];

  @override
  bool get supportsWorkspaceDirectoryCreate => createEnabled;

  @override
  Future<String> createWorkspaceDirectory({
    required String workspaceId,
    required String relativeDirectory,
    required String name,
  }) async {
    final path = relativeDirectory.isEmpty ? name : '$relativeDirectory/$name';
    createdFolders.add(path);
    pages[path] = const MobileWorkspaceDirectoryPage(
      items: [],
      nextOffset: 0,
      hasMore: false,
    );
    return path;
  }

  final delayed = <String, Completer<MobileWorkspaceDirectoryPage>>{};
  final pages = <String, MobileWorkspaceDirectoryPage>{};

  @override
  Future<MobileWorkspaceDirectoryPage> listWorkspaceDirectory({
    required String workspaceId,
    String relativePath = '',
    int offset = 0,
    int limit = 100,
    bool showHidden = false,
    MobileWorkspaceDirectoryView? view,
  }) async {
    loadedFolders.add(relativePath);
    final pending = delayed[relativePath];
    if (pending != null) return pending.future;
    final page = pages[relativePath];
    if (page != null) return page;
    return MobileWorkspaceDirectoryPage(
      items: relativePath.isEmpty
          ? const <MobileWorkspaceDirectoryEntry>[
              MobileWorkspaceDirectoryEntry(
                name: 'src',
                relativePath: 'src',
                isDirectory: true,
                sizeBytes: 0,
              ),
              MobileWorkspaceDirectoryEntry(
                name: 'notes',
                relativePath: 'notes',
                isDirectory: true,
                sizeBytes: 0,
              ),
              MobileWorkspaceDirectoryEntry(
                name: 'secret.txt',
                relativePath: 'secret.txt',
                isDirectory: false,
                sizeBytes: 12,
              ),
            ]
          : const <MobileWorkspaceDirectoryEntry>[],
      nextOffset: relativePath.isEmpty ? 3 : 0,
      hasMore: false,
    );
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _StaticConnection extends HostConnectionController {
  _StaticConnection(this.client);
  final MobileRuntimeClient client;

  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;

  void disconnect() => state = const AsyncLoading();
  void connect(MobileRuntimeClient next) => state = AsyncData(next);
}

void main() {
  testWidgets(
    'move destination picker lists only folders and returns selected directory',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final client = _FolderClient();
      String? selected;
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            hostConnectionControllerProvider.overrideWith2(
              (_) => _StaticConnection(client),
            ),
          ],
          child: MaterialApp(
            home: Builder(
              builder: (context) => Scaffold(
                body: Center(
                  child: FilledButton(
                    onPressed: () async {
                      selected = await Navigator.of(context).push<String>(
                        MaterialPageRoute<String>(
                          builder: (_) => const WorkspaceDirectoryPickerScreen(
                            hostId: 'host',
                            workspaceId: 'ws',
                            sourceDirectory: 'notes',
                            fileName: 'demo.md',
                          ),
                        ),
                      );
                    },
                    child: const Text('Choose folder'),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Choose folder'));
      await tester.pumpAndSettle();
      expect(find.text('src'), findsOneWidget);
      expect(find.text('secret.txt'), findsNothing);
      expect(find.text('Destination: /demo.md'), findsOneWidget);
      await tester.tap(find.text('src'));
      await tester.pumpAndSettle();
      expect(find.text('Destination: /src/demo.md'), findsOneWidget);
      await tester.tap(find.text('Select this folder'));
      await tester.pumpAndSettle();
      expect(selected, 'src');
      expect(client.loadedFolders, containsAll(<String>['', 'src']));

      // The workspace root is a valid destination represented by ''.
      await tester.tap(find.text('Choose folder'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Select this folder'));
      await tester.pumpAndSettle();
      expect(selected, '');

      // Moving a file into its existing parent must not be offered.
      await tester.tap(find.text('Choose folder'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('notes'));
      await tester.pumpAndSettle();
      final disabled = tester.widget<FilledButton>(
        find.widgetWithText(FilledButton, 'Select this folder'),
      );
      expect(disabled.onPressed, isNull);
    },
  );

  testWidgets(
    'destination stays disabled until fresh directory verification; replacement client never sees old cached folders',
    (tester) async {
      final original = _FolderClient();
      final replacement = _FolderClient();
      final controller = _StaticConnection(original);
      final container = ProviderContainer(
        overrides: [
          hostConnectionControllerProvider.overrideWith2((_) => controller),
        ],
      );
      addTearDown(container.dispose);
      final subscription = container.listen(
        hostConnectionControllerProvider('host'),
        (_, _) {},
      );
      addTearDown(subscription.close);
      await tester.pump();
      final cache = container.read(mobileWorkspaceBrowseCacheProvider);
      cache.recordDirectory(
        ('host', 'ws', '', false),
        original,
        [
          const MobileWorkspaceDirectoryEntry(
            name: 'cached-only',
            relativePath: 'cached-only',
            isDirectory: true,
            sizeBytes: 0,
          ),
        ],
        0,
      );
      original.delayed[''] = Completer<MobileWorkspaceDirectoryPage>();
      replacement.delayed[''] = Completer<MobileWorkspaceDirectoryPage>();
      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: const MaterialApp(
            home: WorkspaceDirectoryPickerScreen(
              hostId: 'host',
              workspaceId: 'ws',
              sourceDirectory: 'notes',
              fileName: 'demo.md',
            ),
          ),
        ),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 150));
      final select = find.widgetWithText(FilledButton, 'Select this folder');
      expect(tester.widget<FilledButton>(select).onPressed, isNull);
      expect(
        find.byKey(const ValueKey('mobile-destination-cache-verifying')),
        findsOneWidget,
      );
      expect(
        tester
            .widget<ListTile>(
              find.ancestor(
                of: find.text('cached-only'),
                matching: find.byType(ListTile),
              ),
            )
            .onTap,
        isNull,
      );
      controller.disconnect();
      await tester.pump();
      expect(find.text('cached-only'), findsNothing);
      expect(tester.widget<FilledButton>(select).onPressed, isNull);
      controller.connect(replacement);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 100));
      expect(replacement.loadedFolders, ['']);
      original.delayed['']!.complete(
        const MobileWorkspaceDirectoryPage(
          items: [
            MobileWorkspaceDirectoryEntry(
              name: 'late',
              relativePath: 'late',
              isDirectory: true,
              sizeBytes: 0,
            ),
          ],
          nextOffset: 1,
          hasMore: false,
        ),
      );
      await tester.pump();
      expect(find.text('late'), findsNothing);
      expect(tester.widget<FilledButton>(select).onPressed, isNull);
      replacement.delayed['']!.complete(
        const MobileWorkspaceDirectoryPage(
          items: [
            MobileWorkspaceDirectoryEntry(
              name: 'new-folder',
              relativePath: 'new-folder',
              isDirectory: true,
              sizeBytes: 0,
            ),
          ],
          nextOffset: 1,
          hasMore: false,
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('new-folder'), findsOneWidget);
      expect(tester.widget<FilledButton>(select).onPressed, isNotNull);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'picker supports nested breadcrumb and system back and rejects a non-child host result',
    (tester) async {
      final client = _FolderClient();
      client.pages['src'] = const MobileWorkspaceDirectoryPage(
        items: [
          MobileWorkspaceDirectoryEntry(
            name: 'nested',
            relativePath: 'src/nested',
            isDirectory: true,
            sizeBytes: 0,
          ),
        ],
        nextOffset: 1,
        hasMore: false,
      );
      client.pages['src/nested'] = const MobileWorkspaceDirectoryPage(
        items: [
          MobileWorkspaceDirectoryEntry(
            name: 'wrong',
            relativePath: '../wrong',
            isDirectory: true,
            sizeBytes: 0,
          ),
        ],
        nextOffset: 1,
        hasMore: false,
      );
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            hostConnectionControllerProvider.overrideWith2(
              (_) => _StaticConnection(client),
            ),
          ],
          child: MaterialApp(
            home: Builder(
              builder: (context) => Scaffold(
                body: TextButton(
                  onPressed: () => Navigator.of(context).push<String>(
                    MaterialPageRoute<String>(
                      builder: (_) => const WorkspaceDirectoryPickerScreen(
                        hostId: 'host',
                        workspaceId: 'ws',
                        sourceDirectory: 'notes',
                        fileName: 'demo.md',
                      ),
                    ),
                  ),
                  child: const Text('Open picker'),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open picker'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey<String>('src')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey<String>('src/nested')));
      await tester.pumpAndSettle();
      expect(find.text('wrong'), findsNothing);
      expect(find.textContaining('Folder listing changed'), findsOneWidget);
      expect(
        tester
            .widget<FilledButton>(
              find.widgetWithText(FilledButton, 'Select this folder'),
            )
            .onPressed,
        isNull,
      );
      // Android system Back moves up one level rather than dismissing the picker.
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(find.text('Destination: /src/demo.md'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('mobile-folder-ancestor-')));
      await tester.pumpAndSettle();
      expect(find.text('Destination: /demo.md'), findsOneWidget);
      expect(client.loadedFolders, ['', 'src', 'src/nested', 'src', '']);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'create destination folder verifies it before selecting without moving automatically',
    (tester) async {
      final client = _FolderClient()..createEnabled = true;
      String? selected;
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            hostConnectionControllerProvider.overrideWith2(
              (_) => _StaticConnection(client),
            ),
          ],
          child: MaterialApp(
            home: Builder(
              builder: (context) => Scaffold(
                body: TextButton(
                  onPressed: () async {
                    selected = await Navigator.of(context).push<String>(
                      MaterialPageRoute<String>(
                        builder: (_) => const WorkspaceDirectoryPickerScreen(
                          hostId: 'host',
                          workspaceId: 'ws',
                          sourceDirectory: 'notes',
                          fileName: 'demo.md',
                        ),
                      ),
                    );
                  },
                  child: const Text('Open picker'),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open picker'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey<String>('src')));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('New folder'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField), 'nested');
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Create folder'));
      await tester.pumpAndSettle();
      expect(client.createdFolders, ['src/nested']);
      expect(client.loadedFolders, ['', 'src', 'src/nested']);
      expect(selected, isNull);
      expect(find.text('Destination: /src/nested/demo.md'), findsOneWidget);
      await tester.tap(find.text('Select this folder'));
      await tester.pumpAndSettle();
      expect(selected, 'src/nested');
      expect(tester.takeException(), isNull);
    },
  );
}
