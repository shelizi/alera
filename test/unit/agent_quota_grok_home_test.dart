import 'package:alera/src/features/agent_quota/application/agent_quota_providers.dart';
import 'package:alera/src/features/agent_quota/infra/runtime_proxy_client.dart';
import 'package:alera/src/features/remote_hosts/domain/ssh_target.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/process/process_runner.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('local quota forwards the configured Grok executable path', () async {
    final runtime = _RecordingRuntimeHostClient();
    final service = AgentQuotaService(_RecordingRuntimeProxyClient(), runtime);

    await service.fetch(
      hostId: 'local',
      target: null,
      settings: const AgentQuotaHostSettings(),
      grokExecutablePath: 'fixture/grok.cmd',
    );

    expect(runtime.payload['grokExecutablePath'], 'fixture/grok.cmd');
  });

  test('local Grok executable path is not sent to remote Hosts', () async {
    final proxy = _RecordingRuntimeProxyClient();
    final service = AgentQuotaService(proxy, _RecordingRuntimeHostClient());

    await service.fetch(
      hostId: 'remote',
      target: null,
      settings: const AgentQuotaHostSettings(),
      grokExecutablePath: 'fixture/grok.cmd',
    );

    expect(proxy.payload, isNot(contains('grokExecutablePath')));
  });
}

class _RecordingRuntimeHostClient implements RuntimeHostClient {
  Map<String, Object?> payload = const <String, Object?>{};

  @override
  Stream<RuntimeHostEvent> get runtimeEvents =>
      const Stream<RuntimeHostEvent>.empty();

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
    Duration? timeout,
  ]) async {
    this.payload = payload;
    return <String, Object?>{
      'snapshots': <Object?>[],
      'environment': <String, Object?>{},
    };
  }
}

class _RecordingRuntimeProxyClient implements RuntimeProxyClient {
  @override
  ProcessRunner get processRunner => throw UnimplementedError('not used');

  Map<String, Object?> payload = const <String, Object?>{};

  @override
  Future<Map<String, Object?>> request({
    required String hostId,
    required SshTarget? target,
    required String type,
    required Map<String, Object?> payload,
    List<String> localEnvironmentNames = const <String>[],
    Duration timeout = const Duration(seconds: 35),
  }) async {
    this.payload = payload;
    return <String, Object?>{'snapshots': <Object?>[]};
  }

  @override
  Future<Map<String, String>> resolveMissingLocalEnvironment(
    List<String> names,
  ) async => const <String, String>{};
}
