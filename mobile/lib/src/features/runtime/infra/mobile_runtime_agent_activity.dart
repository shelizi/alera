part of 'mobile_runtime_client.dart';

mixin MobileRuntimeAgentActivityRequests implements MobileAgentActivityClient {
  Set<String> get runtimeCapabilities;
  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]);

  @override
  bool get supportsAgentActivity =>
      runtimeCapabilities.contains(mobileAgentActivityCapability);

  @override
  Future<List<MobileAgentActivity>> listAgentActivity() async {
    final items = (await requestMap('agentActivity.list'))['items'];
    if (items is! List) {
      throw const FormatException('Agent activity is not a list.');
    }
    return items.map(MobileAgentActivity.decode).nonNulls.toList();
  }

  @override
  Future<void> markAgentActivity(
    MobileAgentActivityMark mark,
    List<MobileAgentTurn> turns,
  ) async {
    const limit = mobileAgentActivityMarkLimit;
    for (var start = 0; start < turns.length; start += limit) {
      await requestMap(mark.method, {
        'items': [
          for (final turn in turns.skip(start).take(limit))
            {'tabId': turn.tabId, 'finishedAt': turn.finishedAt},
        ],
      });
    }
  }
}
