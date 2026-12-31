import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/domain/web_preview_target.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/presentation/web_preview_launchers.dart';
import 'package:alera/src/shared/infra/uri/external_uri_launcher.dart';
import 'package:alera/src/shared/infra/uri/uri_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

class _Workbench extends WorkbenchController {
  final opened = <WebPreviewTarget>[];

  @override
  WorkbenchState build() => const WorkbenchState();

  @override
  Future<WorkspaceTabRecord> openWebPreviewTab({
    required Workspace workspace,
    required WebPreviewTarget target,
    String? targetGroupId,
  }) async {
    opened.add(target);
    return WorkspaceTabRecord(
      id: 'tab',
      workspaceId: workspace.id,
      kind: .webPreview,
      title: target.title,
      createdAt: .utc(2026),
      updatedAt: .utc(2026),
      payload: target.payload,
    );
  }
}

class _Launcher implements ExternalUriLauncher {
  final opened = <Uri>[];

  @override
  Future<void> open(Uri uri) async => opened.add(uri);
}

void main() {
  late _Workbench workbench;
  late _Launcher launcher;
  bool? result;

  Future<void> choose(
    WidgetTester tester,
    String link, {
    bool workspace = true,
  }) async {
    workbench = _Workbench();
    launcher = _Launcher();
    result = null;
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          workbenchControllerProvider.overrideWith(() => workbench),
          externalUriLauncherProvider.overrideWithValue(launcher),
        ],
        child: MaterialApp(
          home: Builder(
            builder: (context) => TextButton(
              onPressed: () async => result = await showWebLinkMenu(
                context,
                position: const Offset(20, 20),
                link: link,
                workspace: workspace
                    ? Workspace(
                        id: 'workspace',
                        projectId: 'project',
                        name: 'Project',
                        path: '/workspace',
                        createdAt: .utc(2026),
                        updatedAt: .utc(2026),
                        kind: .main,
                        status: .active,
                      )
                    : null,
              ),
              child: const Text('link'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('link'));
    await tester.pumpAndSettle();
  }

  testWidgets('the user chooses the tab', (tester) async {
    await choose(tester, 'https://alera.test/a');
    await tester.tap(find.text('Preview in Alera'));
    await tester.pumpAndSettle();
    expect(result, isTrue);
    expect(
      workbench.opened.single,
      WebPreviewTarget.url('https://alera.test/a'),
    );
    expect(launcher.opened, isEmpty);
  });

  testWidgets('or the default browser', (tester) async {
    await choose(tester, 'https://alera.test/a');
    await tester.tap(find.text('Open in Default Browser'));
    await tester.pumpAndSettle();
    expect(result, isFalse);
    expect(workbench.opened, isEmpty);
    expect(launcher.opened.single, Uri.parse('https://alera.test/a'));
  });

  testWidgets('without a workspace only the browser is left', (tester) async {
    await choose(tester, 'https://alera.test/a', workspace: false);
    expect(find.text('Preview in Alera'), findsNothing);
    expect(find.text('Open in Default Browser'), findsOneWidget);
  });

  testWidgets('other links offer nothing', (tester) async {
    await choose(tester, 'file:///etc/passwd');
    expect(result, isFalse);
    expect(find.text('Open in Default Browser'), findsNothing);
  });
}
