part of 'mobile_runtime_client.dart';

mixin MobileRuntimeLanguageNavigationRequests
    implements MobileLanguageNavigationClient {
  Set<String> get runtimeCapabilities;

  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]);

  @override
  bool get supportsLanguageNavigation =>
      runtimeCapabilities.contains(mobileWorkspaceLanguageNavigationCapability);

  void _requireLanguageNavigation() {
    if (!supportsLanguageNavigation) {
      throw UnsupportedError('Update the Host for language navigation.');
    }
  }

  @override
  Future<Set<String>> loadLanguageNavigationStatus(String workspaceId) async {
    _requireLanguageNavigation();
    if (workspaceId.isEmpty || utf8.encode(workspaceId).length > 256) {
      throw const FormatException('Invalid navigation workspace.');
    }
    return parseMobileLanguageStatus(
      await requestMap('mobile.workspaceLanguage.status', {
        'workspaceId': workspaceId,
      }, const Duration(seconds: 10)),
      workspaceId,
    );
  }

  @override
  Future<MobileLanguageNavigationResult> navigateWorkspaceLanguage(
    MobileLanguageNavigationQuery query,
  ) async {
    _requireLanguageNavigation();
    return MobileLanguageNavigationResult.parse(
      await requestMap(
        'mobile.workspaceLanguage.navigate',
        query.toPayload(),
        const Duration(seconds: 45),
      ),
      query,
    );
  }

  @override
  Future<bool> cancelWorkspaceLanguage(String requestToken) async {
    _requireLanguageNavigation();
    if (!mobileNavigationToken(requestToken)) {
      throw const FormatException('Invalid navigation request token.');
    }
    final result = await requestMap('mobile.workspaceLanguage.cancel', {
      'requestToken': requestToken,
    }, const Duration(seconds: 5));
    final canceled = result['canceled'];
    if (canceled is! bool) {
      throw const FormatException('Invalid navigation cancellation receipt.');
    }
    return canceled;
  }
}
