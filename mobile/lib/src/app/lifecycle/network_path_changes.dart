import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

const _channel = EventChannel('dev.leynier.alera/network_path');

/// An advisory default-route change, not proof that a Host is reachable.
/// Native monitors suppress their initial baseline and never expose network IDs,
/// SSIDs, addresses or other network details to Dart.
final class NetworkPathChange {
  const NetworkPathChange({required this.available});

  final bool available;
}

/// One auto-disposed platform subscription shared by all watched Hosts.
/// The normal heartbeat remains the fallback if monitoring is unavailable.
final networkPathChangesProvider =
    StreamProvider.autoDispose<NetworkPathChange?>((ref) async* {
      yield null;
      if (!Platform.isAndroid && !Platform.isIOS) return;
      try {
        await for (final event in _channel.receiveBroadcastStream()) {
          if (event is bool) {
            // A new identity for every event, even for two available routes.
            yield NetworkPathChange(available: event);
          }
        }
      } on PlatformException catch (error, stackTrace) {
        Logger('NetworkPath').warning(
          'network path monitoring unavailable; using heartbeat',
          error,
          stackTrace,
        );
      } on MissingPluginException catch (error, stackTrace) {
        Logger('NetworkPath').warning(
          'network path monitor not installed; using heartbeat',
          error,
          stackTrace,
        );
      }
    });
