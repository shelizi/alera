import 'package:alera_mobile/remote_client.dart';

/// Keeps a browser reconnecting across temporary relay registration gaps.
class WebHostRetryPolicy {
  bool _afterConnectionLoss = false;

  void connected() => _afterConnectionLoss = false;

  /// A working connection ended. Says whether to open it again: the Host had
  /// accepted this browser, so why it ended says nothing about the next one,
  /// and a real refusal shows when it is opened.
  bool connectionLost(Object error) {
    return _afterConnectionLoss =
        error is! RuntimeConnectionReplaced && !_refusedByAccount(error);
  }

  /// Whether an attempt that failed with [error] is made again.
  bool shouldRetry(Object error) {
    // Neither a newer connection, the account nor the Host changes its answer
    // by being asked again.
    if (error is RuntimeConnectionReplaced ||
        error is RelayPeerRefused ||
        _refusedByAccount(error)) {
      return false;
    }
    // A Host that is being replaced can fail for a moment in many ways.
    return _afterConnectionLoss || isRetryableHostFailure(error);
  }

  /// 401: signed out or revoked. 403: not approved, or relay access is off.
  static bool _refusedByAccount(Object error) =>
      error is AleraCloudException &&
      (error.statusCode == 401 || error.statusCode == 403);
}

/// Whether [error] only says that the Host cannot be reached for now, so a
/// chat that is open stays on the page while the next attempt is made. The
/// relay and the account fail in their own ways when the network is gone.
bool keepsOpenChat(Object error) =>
    isRetryableHostFailure(error) ||
    error is AleraCloudException && error.code == 'runtime_unavailable';

/// What a failed greeting means. An error reply on a [connected] socket is the
/// Host saying no, unless it only says to ask again.
Object hostGreetingFailure(Object error, {required bool connected}) {
  final message = switch (error) {
    StateError(:final message) => message,
    MobileRuntimeConflictException(:final message) => message,
    _ => null,
  };
  if (message == null ||
      !connected ||
      message.contains('is busy') ||
      message.startsWith('Client disconnected')) {
    return error;
  }
  return RelayPeerRefused(message);
}
