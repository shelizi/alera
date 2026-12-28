import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'language_navigation.g.dart';

/// The languages the Host can look up definitions in for this workspace.
@Riverpod(retry: neverRetry)
Future<Set<String>> navigableLanguages(
  Ref ref,
  String runtimeId,
  String workspaceId,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  return client.supportsLanguageNavigation
      ? client.loadLanguageNavigationStatus(workspaceId)
      : const {};
}

/// Asks the language server of the Host about the symbol at [caret]. It reads
/// the text as it is in the editor, saved or not.
Future<List<MobileLanguageLocation>> navigateFrom(
  MobileRuntimeClient client,
  DocumentKey document,
  DocumentDraft draft, {
  required int caret,
  required MobileLanguageNavigationKind kind,
}) async => (await client.navigateWorkspaceLanguage(
  .new(
    workspaceId: document.workspaceId,
    requestToken: newMobileNavigationToken(),
    relativePath: document.path,
    expectedSha256: draft.originalSha256,
    text: draft.text,
    caretUtf16: caret,
    kind: kind,
  ),
)).locations;
