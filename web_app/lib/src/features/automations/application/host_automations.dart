import 'package:alera_mobile/automation_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'host_automations.g.dart';

/// The automations saved on a Host.
@Riverpod(retry: neverRetry)
Future<List<MobileAutomation>> hostAutomations(
  Ref ref,
  String runtimeId, {
  required bool includeTrashed,
}) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  if (!client.supportsAutomations) {
    throw UnsupportedError('Update Alera on the computer to use this here.');
  }
  return MobileRuntimeAutomationRepository(client)
      .list(includeTrashed: includeTrashed);
}
