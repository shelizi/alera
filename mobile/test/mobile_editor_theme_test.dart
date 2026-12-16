import 'package:alera_editor_theme/alera_editor_theme.dart';
import 'package:alera_mobile/src/features/settings/presentation/mobile_editor_theme_tile.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_editor_theme_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_syntax.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_theme.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_syntax_controller.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_editor_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:shared_preferences_platform_interface/in_memory_shared_preferences_async.dart';
import 'package:shared_preferences_platform_interface/shared_preferences_async_platform_interface.dart';

class _ThemeRepository implements MobileEditorThemeRepository {
  String value = mobileEditorSystemTheme;
  @override
  Future<String> load() async => value;
  @override
  Future<void> save(String name) async => value = name;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() {
    SharedPreferencesAsyncPlatform.instance =
        InMemorySharedPreferencesAsync.empty();
  });

  test(
    'all ten Classic presets resolve and persist; invalid names fall back',
    () async {
      expect(editorSyntaxThemeCatalog, hasLength(10));
      final repository = LocalMobileEditorThemeRepository();
      expect(await repository.load(), mobileEditorSystemTheme);
      for (final name in editorSyntaxThemeNames) {
        await repository.save(name.toLowerCase());
        expect(await LocalMobileEditorThemeRepository().load(), name);
        expect(editorSyntaxRootStyleForName(name).color, isNotNull);
        expect(editorSyntaxRootStyleForName(name).backgroundColor, isNotNull);
      }
      await SharedPreferencesAsync().setString(
        mobileEditorThemeKey,
        'future theme',
      );
      expect(await repository.load(), mobileEditorSystemTheme);
    },
  );

  test('worker retains exact theme scope and logical token classes', () {
    final tokens = highlightMobileWorkspaceSyntax((
      text: 'return "text"; // note',
      language: 'dart',
    ));
    expect(
      tokens.any(
        (t) => t.scope == 'keyword' && t.kind == MobileSyntaxKind.keyword,
      ),
      isTrue,
    );
    expect(
      tokens.any(
        (t) => t.scope == 'string' && t.kind == MobileSyntaxKind.string,
      ),
      isTrue,
    );
    expect(
      tokens.any(
        (t) => t.scope == 'comment' && t.kind == MobileSyntaxKind.comment,
      ),
      isTrue,
    );
  });

  testWidgets(
    'changing presets recolors existing tokens without reparsing or changing draft',
    (tester) async {
      var parses = 0;
      final controller = MobileWorkspaceSyntaxController(
        path: 'main.dart',
        text: 'return',
        debounce: const Duration(milliseconds: 1),
        worker: (_) async {
          parses++;
          return [
            (
              start: 0,
              end: 6,
              kind: MobileSyntaxKind.keyword,
              scope: 'keyword',
            ),
          ];
        },
      );
      addTearDown(controller.dispose);
      late BuildContext context;
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (c) {
              context = c;
              return const SizedBox();
            },
          ),
        ),
      );
      await tester.pump(const Duration(milliseconds: 5));
      final original = controller.value;
      for (final entry in editorSyntaxThemeCatalog) {
        controller.themeName = entry.name;
        final span = controller.buildTextSpan(
          context: context,
          withComposing: false,
        );
        expect(
          span.children!.single.style?.color,
          entry.theme['keyword']?.color ?? entry.theme['root']?.color,
        );
        expect(controller.themeRootStyle, entry.theme['root']);
        expect(span.toPlainText(), 'return');
        expect(controller.value, original);
      }
      await tester.pump(const Duration(milliseconds: 10));
      expect(parses, 1);
    },
  );

  testWidgets(
    'settings chooser exposes Classic presets and retains selection after remount',
    (tester) async {
      final repository = _ThemeRepository();
      Future<void> mount() async {
        await tester.pumpWidget(
          ProviderScope(
            overrides: [
              mobileEditorThemeRepositoryProvider.overrideWithValue(repository),
            ],
            child: const MaterialApp(
              home: Scaffold(body: MobileEditorThemeTile()),
            ),
          ),
        );
        await tester.pumpAndSettle();
      }

      await mount();
      expect(find.text('System (adaptive)'), findsOneWidget);
      await tester.tap(find.text('Editor Theme'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('Monokai'));
      await tester.tap(find.text('Monokai'));
      await tester.pumpAndSettle();
      expect(repository.value, 'Monokai');
      await tester.pumpWidget(const SizedBox());
      await mount();
      expect(find.text('Monokai'), findsOneWidget);
    },
  );

  testWidgets(
    'live preset changes update open code field foreground and background',
    (tester) async {
      final repository = _ThemeRepository();
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            mobileEditorThemeRepositoryProvider.overrideWithValue(repository),
          ],
          child: const MaterialApp(
            home: WorkspaceTextEditorScreen(
              hostId: 'host',
              workspaceId: 'workspace',
              relativePath: 'file.txt',
              originalText: 'original',
              originalSha256: 'sha',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final field = find.byKey(const ValueKey('workspace-text-editor'));
      await tester.enterText(field, 'my draft');
      await tester.pump();
      final controller = tester.widget<TextField>(field).controller!;
      final container = ProviderScope.containerOf(tester.element(field));
      await tester.runAsync(
        () => container
            .read(mobileEditorThemeControllerProvider.notifier)
            .save('Nord'),
      );
      await tester.pumpAndSettle();
      final root = editorSyntaxRootStyleForName('Nord');
      final updated = tester.widget<TextField>(field);
      expect(updated.style?.color, root.color);
      expect(updated.decoration?.fillColor, root.backgroundColor);
      expect(updated.controller, same(controller));
      expect(controller.text, 'my draft');
    },
  );
}
