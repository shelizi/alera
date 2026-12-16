import 'dart:async';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/prompt_attachment_providers.dart';
import 'package:alera_mobile/src/features/workbench/infra/prompt_file_picker.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_upload_screen.dart';
import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

class _Picker implements PromptFilePicker {
  int calls = 0;
  int reads = 0;
  int size = 3;
  @override
  Future<PromptFile?> pickFile() async {
    calls++;
    return PromptFile(
      name: 'report.bin',
      sizeBytes: size,
      openRead: () async* {
        reads++;
        yield [0, 255, 128];
      },
    );
  }
}

class _Client implements MobileRuntimeClient {
  final reviews = <(String, String, String, int)>[];
  final uploads = <String>[];
  final pending = <Completer<void>>[];
  bool delay = false;
  bool uncertain = false;
  @override
  bool get supportsWorkspaceUpload => true;

  @override
  Future<MobileWorkspaceUploadReview> reviewWorkspaceUpload({
    required String workspaceId,
    required String relativeDirectory,
    required String name,
    required int sizeBytes,
  }) async {
    reviews.add((workspaceId, relativeDirectory, name, sizeBytes));
    if (name == 'report.bin') {
      throw const MobileRuntimeConflictException(
        code: 'mobile_workspace_upload_exists',
        message: 'exists',
      );
    }
    return MobileWorkspaceUploadReview(
      workspaceId: workspaceId,
      relativeDirectory: relativeDirectory,
      name: name,
      sizeBytes: sizeBytes,
      token: 'a' * 64,
    );
  }

  @override
  Future<MobileWorkspaceUploadReceipt> uploadWorkspaceFile({
    required MobileWorkspaceUploadReview review,
    required Stream<List<int>> Function() openRead,
    required bool Function() isCurrent,
    void Function(int, int)? onProgress,
    void Function()? onCommitting,
  }) async {
    uploads.add(review.relativePath);
    if (delay) {
      final gate = Completer<void>();
      pending.add(gate);
      await gate.future;
    }
    if (!isCurrent()) throw const WorkspaceUploadCancelled();
    var total = 0;
    await for (final bytes in openRead()) {
      total += bytes.length;
      onProgress?.call(total, review.sizeBytes);
    }
    if (!isCurrent()) throw const WorkspaceUploadCancelled();
    onCommitting?.call();
    if (uncertain) throw const WorkspaceUploadUnconfirmed();
    return MobileWorkspaceUploadReceipt(
      relativePath: review.relativePath,
      sizeBytes: total,
      sha256: 'b' * 64,
    );
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Connection extends HostConnectionController {
  _Connection(this.client);
  final MobileRuntimeClient client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

Future<void> _mount(
  WidgetTester tester,
  _Client client,
  _Picker picker,
  bool Function() current,
  VoidCallback commit, {
  ValueNotifier<Locale>? language,
}) async {
  final locale = language ?? ValueNotifier<Locale>(const Locale('en'));
  if (language == null) addTearDown(locale.dispose);
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(client),
        ),
        promptFilePickerProvider.overrideWith((_) => picker),
      ],
      child: ValueListenableBuilder<Locale>(
        valueListenable: locale,
        builder: (_, value, _) => MaterialApp(
          locale: value,
          supportedLocales: mobileSupportedLocales,
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(context)
                .copyWith(textScaler: TextScaler.linear(1.25)),
            child: child!,
          ),
          home: WorkspaceFileUploadScreen(
            hostId: 'host',
            workspaceId: 'ws',
            directory: 'assets',
            client: client,
            isCurrent: current,
            onCommitAttempted: commit,
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> tap(WidgetTester tester, Finder finder) async {
  if (finder.evaluate().isEmpty) {
    await tester.scrollUntilVisible(
      finder,
      120,
      scrollable: find.byType(Scrollable).first,
    );
  }
  await tester.ensureVisible(finder);
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

Future<void> chooseAndReview(WidgetTester tester) async {
  await tap(tester, find.text('Choose file'));
  await tester.enterText(
    find.byKey(const ValueKey('workspace-upload-name')),
    'new.bin',
  );
  await tester.testTextInput.receiveAction(TextInputAction.done);
  await tester.pumpAndSettle();
  await tap(tester, find.text('Review destination'));
}

void main() {
  testWidgets(
    '320dp upload reviews name conflict and requires explicit confirmation',
    (tester) async {
      final client = _Client();
      final picker = _Picker();
      var commits = 0;
      await _mount(tester, client, picker, () => true, () => commits++);
      expect(find.text('/assets'), findsOneWidget);
      expect(picker.calls, 0);
      expect(client.reviews, isEmpty);
      await tap(tester, find.text('Choose file'));
      expect(picker.calls, 1);
      expect(picker.reads, 0);
      await tap(tester, find.text('Review destination'));
      expect(find.textContaining('already has this name'), findsOneWidget);
      expect(client.uploads, isEmpty);
      await tester.enterText(
        find.byKey(const ValueKey('workspace-upload-name')),
        'another.bin',
      );
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      await tap(tester, find.text('Review destination'));
      expect(client.reviews, [
        ('ws', 'assets', 'report.bin', 3),
        ('ws', 'assets', 'another.bin', 3),
      ]);
      expect(find.text('assets/another.bin'), findsOneWidget);
      expect(picker.reads, 0);
      await tap(tester, find.text('Upload file'));
      expect(client.uploads, ['assets/another.bin']);
      expect(picker.reads, 1);
      expect(commits, 1);
      expect(find.textContaining('Host confirmed'), findsOneWidget);
      expect(find.text('Done'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'name change invalidates review and unsafe names cannot be reviewed',
    (tester) async {
      final client = _Client();
      final picker = _Picker();
      await _mount(tester, client, picker, () => true, () {});
      await chooseAndReview(tester);
      expect(find.text('Upload file'), findsOneWidget);
      await tester.enterText(
        find.byKey(const ValueKey('workspace-upload-name')),
        '../bad.bin',
      );
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(find.text('Upload file'), findsNothing);
      expect(
        tester
            .widget<FilledButton>(
              find.byKey(const ValueKey('workspace-upload-review')),
            )
            .onPressed,
        isNull,
      );
      expect(client.reviews.length, 1);
      expect(picker.reads, 0);
    },
  );

  testWidgets('cancellation and Host retirement fence an in-flight upload', (
    tester,
  ) async {
    final client = _Client()..delay = true;
    final picker = _Picker();
    var current = true;
    var commits = 0;
    await _mount(tester, client, picker, () => current, () => commits++);
    await chooseAndReview(tester);
    await tester.tap(find.text('Upload file'));
    await tester.pump();
    expect(client.pending.length, 1);
    await tester.ensureVisible(find.text('Cancel upload'));
    await tester.tap(find.text('Cancel upload'));
    await tester.pump();
    client.pending.first.complete();
    await tester.pumpAndSettle();
    expect(find.textContaining('Upload cancelled'), findsOneWidget);
    expect(picker.reads, 0);
    expect(commits, 0);
    await tap(tester, find.text('Review destination'));
    await tester.tap(find.text('Upload file'));
    await tester.pump();
    expect(client.pending.length, 2);
    current = false;
    await tester.pump(const Duration(milliseconds: 500));
    client.pending.last.complete();
    await tester.pumpAndSettle();
    expect(find.textContaining('Host or folder changed'), findsOneWidget);
    expect(picker.reads, 0);
    expect(commits, 0);
    expect(find.text('Upload file'), findsNothing);
  });

  testWidgets(
    'uncertain completion blocks retry and refreshes parent on exit',
    (tester) async {
      final client = _Client()..uncertain = true;
      final picker = _Picker();
      var commits = 0;
      final language = ValueNotifier<Locale>(const Locale('en'));
      addTearDown(language.dispose);
      await _mount(
        tester,
        client,
        picker,
        () => true,
        () => commits++,
        language: language,
      );
      await chooseAndReview(tester);
      await tap(tester, find.text('Upload file'));
      expect(commits, 1);
      expect(
        find.textContaining('Upload result is unconfirmed'),
        findsOneWidget,
      );
      expect(find.text('Upload file'), findsNothing);
      expect(find.text('Review destination'), findsNothing);
      language.value = const Locale('zh', 'CN');
      await tester.pumpAndSettle();
      expect(find.textContaining('上传结果尚未确认'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('workspace-upload-confirm')),
        findsNothing,
      );
      expect(
        find.byKey(const ValueKey('workspace-upload-review')),
        findsNothing,
      );
      expect(commits, 1);
      expect(client.uploads.length, 1);
    },
  );
}
