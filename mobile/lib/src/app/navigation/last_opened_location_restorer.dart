import 'dart:async';

import 'package:alera_mobile/src/app/app_navigation.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location_coordinator.dart';
import 'package:alera_mobile/src/features/hosts/application/paired_hosts_controller.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/push_notifications/application/pending_push_intent_controller.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/runtime_workspaces_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

final _logger = Logger('LastOpenedLocationRestorer');
const _restoreWorkspaceTimeout = Duration(seconds: 10);

Future<void> restoreLastOpenedLocation(
  WidgetRef ref, {
  required bool Function() isMounted,
  Duration workspaceTimeout = _restoreWorkspaceTimeout,
}) async {
  if (!isMounted() || ref.read(pendingPushIntentControllerProvider) != null) {
    return;
  }
  final coordinator = ref.read(lastOpenedLocationCoordinatorProvider);
  final token = coordinator.beginRestore();
  bool stillActive() =>
      isMounted() &&
      coordinator.isRestoreActive(token) &&
      ref.read(pendingPushIntentControllerProvider) == null;

  final saved = await coordinator.loadForRestore(token);
  if (saved == null || !stillActive()) {
    coordinator.completeRestore(token);
    return;
  }

  final host = await _resolveHost(ref, saved);
  if (host == null || !stillActive()) {
    coordinator.completeRestore(token);
    return;
  }

  final navigator = aleraNavigatorKey.currentState;
  if (navigator == null || aleraRouteObserver.topRoute?.isFirst != true) {
    coordinator.completeRestore(token);
    return;
  }

  final hostRoute = MaterialPageRoute<void>(
    builder: (_) => RuntimeWorkspacesScreen(
      host: host,
      initialSection: saved.section,
      recordInitialLocation: false,
    ),
  );
  unawaited(navigator.push<void>(hostRoute));

  final workspaceId = saved.workspaceId;
  if (workspaceId == null) {
    coordinator.completeRestore(token);
    return;
  }

  try {
    final workspace = await () async {
      final client = await ref.read(workspaceClientProvider(host.id).future);
      final workspaces = await client.listWorkspaces();
      return workspaces.where((item) => item.id == workspaceId).firstOrNull;
    }().timeout(workspaceTimeout);

    if (!stillActive() || !identical(aleraRouteObserver.topRoute, hostRoute)) {
      coordinator.completeRestore(token);
      return;
    }

    if (workspace == null) {
      coordinator.recordHost(
        hostId: host.id,
        runtimeId: host.runtimeId,
        section: saved.section,
      );
      _showMessage('The workspace is no longer available');
      return;
    }

    coordinator.completeRestore(token);
    unawaited(
      navigator.push<void>(
        MaterialPageRoute<void>(
          builder: (_) => WorkspaceTabsScreen(
            hostId: host.id,
            workspace: workspace,
            initialTabId: saved.tabId,
          ),
        ),
      ),
    );
  } on Object catch (error, stackTrace) {
    _logger.warning(
      'Could not restore last opened workspace $workspaceId on host ${host.id}',
      error,
      stackTrace,
    );
    if (!stillActive() || !identical(aleraRouteObserver.topRoute, hostRoute)) {
      coordinator.completeRestore(token);
      return;
    }
    coordinator.completeRestore(token);
    _showMessage(
      'Could not reopen your last workspace while the host is unavailable',
    );
  }
}

Future<PairedHostProfile?> _resolveHost(
  WidgetRef ref,
  LastOpenedLocation location,
) async {
  try {
    final paired = await ref.read(pairedHostsControllerProvider.future);
    final localMatch = _matchHost(paired, location);
    if (localMatch != null) {
      return localMatch;
    }
    final available = await ref.read(availableHostsProvider.future);
    return _matchHost(available, location);
  } on Object catch (error, stackTrace) {
    _logger.warning(
      'Could not resolve saved host ${location.hostId} during restore',
      error,
      stackTrace,
    );
    return null;
  }
}

PairedHostProfile? _matchHost(
  List<PairedHostProfile> hosts,
  LastOpenedLocation location,
) {
  return hosts.where((item) => item.id == location.hostId).firstOrNull ??
      hosts.where((item) => item.runtimeId == location.runtimeId).firstOrNull;
}

void _showMessage(String message) {
  final context = aleraNavigatorKey.currentContext;
  if (context == null) {
    return;
  }
  ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(message)));
}
