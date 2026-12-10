import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_history.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

typedef _HistoryResumeKey = ({
  String hostId,
  String workspaceId,
  String projectId,
  String provider,
  String accountId,
  String sessionId,
});

/// Preserve an ambiguous launch receipt across route navigation, not on disk.
/// Never evict an unconfirmed request to make room for a fresh mutation.
final mobileHistoryResumeTrackerProvider = Provider<MobileHistoryResumeTracker>(
  (ref) => MobileHistoryResumeTracker(),
);

class MobileHistoryResumeTracker {
  static const maxPending = 50;
  final _pending = <_HistoryResumeKey, MobileHistoryResumeRequest>{};

  _HistoryResumeKey _key(String host, MobileHistorySource source) => (
    hostId: host,
    workspaceId: source.workspaceId,
    projectId: source.projectId,
    provider: source.provider,
    accountId: source.accountId,
    sessionId: source.providerSessionId,
  );

  MobileHistoryResumeRequest? pending(
    String host,
    MobileHistorySource source,
  ) => _pending[_key(host, source)];

  MobileHistoryResumeRequest reserve(
    String host,
    MobileHistorySource source,
    String profile,
  ) {
    final key = _key(host, source);
    final previous = _pending[key];
    if (previous != null) return previous;
    if (host.trim().isEmpty ||
        !source.valid ||
        profile.trim().isEmpty ||
        _pending.length >= maxPending) {
      throw StateError('Cannot reserve another historical resume.');
    }
    return _pending[key] = MobileHistoryResumeRequest.create(source, profile);
  }

  /// Only discard the exact pending request after an independently verified
  /// location or a matching resume acknowledgement.
  void acknowledge(String host, MobileHistoryResumeRequest request) {
    final key = _key(host, request.source);
    if (identical(_pending[key], request)) _pending.remove(key);
  }
}
