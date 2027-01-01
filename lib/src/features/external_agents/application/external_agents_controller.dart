import 'dart:async';

import 'package:alera/src/features/external_agents/domain/external_access.dart';
import 'package:alera/src/features/external_agents/domain/slack_connector.dart';
import 'package:alera/src/features/external_agents/infra/runtime_external_agents_repository.dart';
import 'package:flutter/foundation.dart';

const int externalAuditPage = 20;

/// Owns the requests of the external Agents page. Every change is followed by a
/// fresh `external.access`, because the reply of a change may leave out why a
/// project is blocked.
class ExternalAgentsController extends ChangeNotifier {
  ExternalAgentsController(this._repository) {
    _changes = _repository.changes.listen((_) => unawaited(refresh()));
    _connectorChanges = _repository.connectorChanges.listen(
      (_) => unawaited(refreshSlack()),
    );
    unawaited(refresh());
    unawaited(refreshSlack());
  }

  final RuntimeExternalAgentsRepository _repository;
  late final StreamSubscription<void> _changes;
  late final StreamSubscription<void> _connectorChanges;

  ExternalAccess? access;

  /// Why the page could not be read.
  Object? loadError;

  /// Why the last change was refused.
  Object? error;
  bool busy = false;

  /// Why a project that the user tried to open was refused.
  final Map<String, String> refused = <String, String>{};

  /// Null while it is read, and where the Host has no connector requests.
  SlackConnector? slack;

  List<ExternalAuditRecord> audit = const <ExternalAuditRecord>[];
  bool auditLoaded = false;
  bool auditHasMore = false;
  Object? auditError;

  int _read = 0;
  bool _disposed = false;

  Future<void> refresh() async {
    final read = ++_read;
    try {
      final value = await _repository.access();
      if (_disposed || read != _read) return;
      access = value;
      loadError = null;
    } catch (failure) {
      if (_disposed || read != _read) return;
      loadError = failure;
    }
    _notify();
  }

  /// Why the connector could not be read. What was read before stays.
  Object? slackError;
  int _slackRead = 0;

  Future<void> refreshSlack() async {
    final read = ++_slackRead;
    try {
      final value = await _repository.slack();
      if (_disposed || read != _slackRead) return;
      slack = value;
      slackError = null;
    } catch (failure) {
      if (_disposed || read != _slackRead) return;
      // A Host without these requests shows no such section.
      if (failure.toString().contains('Unknown terminal host request')) {
        slack = null;
        slackError = null;
      } else {
        slackError = failure;
      }
    }
    _notify();
  }

  /// The reply holds the new connector, so a second save cannot make another.
  Future<void> _store(SlackConnector connector) async {
    final stored = await _repository.saveSlack(connector);
    if (!stored.saved) return;
    _slackRead++;
    slack = stored;
    slackError = null;
  }

  bool turningOff = false;

  /// Not held back by another request, because it stops messages in the name
  /// of the user.
  Future<void> turnOffSlack() async {
    final current = slack;
    if (current == null || !current.saved || turningOff) return;
    turningOff = true;
    error = null;
    _notify();
    try {
      await _store(current.copyWith(enabled: false));
    } catch (failure) {
      error = failure;
    }
    await refreshSlack();
    turningOff = false;
    _notify();
  }

  Future<bool> _change(Future<void> Function() action) async {
    if (busy) return false;
    busy = true;
    error = null;
    _notify();
    var done = true;
    try {
      await action();
    } catch (failure) {
      done = false;
      error = failure;
    }
    await refresh();
    busy = false;
    _notify();
    return done;
  }

  Future<bool> _setAccess({
    bool? enabled,
    List<ExternalSharedProject>? projects,
    List<String>? denyGlobs,
  }) {
    final now = access;
    if (now == null) return Future<bool>.value(false);
    return _change(
      () => _repository.setAccess(
        expectedRevision: now.revision,
        enabled: enabled ?? now.enabled,
        projects: projects ?? now.projects,
        denyGlobs: denyGlobs ?? now.denyGlobs,
      ),
    );
  }

  Future<bool> setEnabled(bool enabled) => _setAccess(enabled: enabled);

  /// Shares a project read-only or with writing, or takes it back with null.
  Future<void> setProject(
    String projectId, {
    required bool? allowWrite,
    bool allowCommands = false,
  }) async {
    final now = access;
    if (now == null) return;
    refused.remove(projectId);
    final done = await _setAccess(
      projects: <ExternalSharedProject>[
        for (final project in now.projects)
          if (project.projectId != projectId) project,
        if (allowWrite != null)
          ExternalSharedProject(
            projectId: projectId,
            allowWrite: allowWrite,
            allowCommands: allowWrite && allowCommands,
          ),
      ],
    );
    if (!done && allowWrite != null && error != null) {
      refused[projectId] = error.toString();
      _notify();
    }
  }

  Future<bool> setDenyGlobs(List<String> globs) => _setAccess(denyGlobs: globs);

  Future<bool> confirmGrant({
    required String grantId,
    required bool canWrite,
    String? agentId,
    String? displayName,
  }) => _change(
    () => _repository.confirmGrant(
      grantId: grantId,
      canWrite: canWrite,
      agentId: agentId,
      displayName: displayName,
    ),
  );

  Future<bool> revokeGrant(String grantId) =>
      _change(() => _repository.revokeGrant(grantId));

  Future<bool> revokeAgent(String agentId) =>
      _change(() => _repository.revokeAgent(agentId));

  Future<bool> updateAgent(
    String agentId, {
    bool? canWrite,
    bool? allowCommands,
    int? maxConcurrent,
  }) => _change(
    () => _repository.updateAgent(
      agentId,
      canWrite: canWrite,
      allowCommands: allowCommands,
      maxConcurrent: maxConcurrent,
    ),
  );

  Future<void> loadAudit({bool more = false}) async {
    try {
      final items = await _repository.audit(
        before: more && audit.isNotEmpty ? audit.last.id : null,
        limit: externalAuditPage,
      );
      audit = more ? <ExternalAuditRecord>[...audit, ...items] : items;
      auditHasMore = items.length == externalAuditPage;
      auditLoaded = true;
      auditError = null;
    } catch (failure) {
      auditError = failure;
    }
    _notify();
  }

  Future<bool> saveSlack(SlackConnector connector) async {
    if (turningOff) return false;
    final done = await _change(() => _store(connector));
    await refreshSlack();
    return done;
  }

  /// Null when it was stored, or why not, with the secret taken out.
  Future<String?> setSecret(String secret, String value) async {
    final id = slack?.id ?? '';
    if (id.isEmpty) return 'Save the Slack settings first.';
    try {
      await _repository.setSecret(id, secret, value);
    } catch (failure) {
      return failure.toString().replaceAll(value, '…');
    }
    await refreshSlack();
    return null;
  }

  /// What the last test message said: empty when it was sent.
  String? testResult;

  Future<void> testSlack() async {
    final id = slack?.id ?? '';
    if (id.isEmpty) return;
    testResult = null;
    await _change(() async {
      testResult = await _repository.testSlack(id) ?? '';
    });
    await refreshSlack();
  }

  void _notify() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    unawaited(_changes.cancel());
    unawaited(_connectorChanges.cancel());
    super.dispose();
  }
}
