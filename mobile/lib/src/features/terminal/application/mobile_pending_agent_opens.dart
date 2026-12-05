import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:crypto/crypto.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

typedef MobileAgentOpenScope = (String hostId, String workspaceId);

/// An unresolved immutable launch identity. It contains no prompt, command,
/// executable path or credential. Only the local paired phone stores it.
class MobilePendingAgentOpen {
  MobilePendingAgentOpen(this.choice, this.mutationId, {this.restored = false});

  final MobileAgentTerminalChoice choice;
  final String mutationId;
  final bool restored;
  bool _running = false;
  bool get running => _running;

  Map<String, Object?> toJson() => {
    'version': 1,
    'id': choice.id,
    'name': choice.name,
    'agentType': choice.agentType,
    'kind': choice.kind.name,
    'mutationId': mutationId,
  };

  factory MobilePendingAgentOpen.fromJson(Object? raw) {
    if (raw is! Map<String, dynamic> || raw['version'] != 1) {
      throw const FormatException('Invalid pending Agent launch record.');
    }
    String field(String key, int limit) {
      final value = raw[key];
      if (value is! String ||
          value.trim().isEmpty ||
          value.length > limit ||
          value.contains('\u0000') ||
          value.contains('\r') ||
          value.contains('\n')) {
        throw const FormatException('Invalid pending Agent launch identity.');
      }
      return value;
    }

    final id = field('id', 1024);
    final name = field('name', 1024);
    final agentType = field('agentType', 128);
    final kind = switch (raw['kind']) {
      'installed' => MobileAgentTerminalKind.installed,
      'profile' => MobileAgentTerminalKind.profile,
      _ => throw const FormatException('Invalid pending Agent launch kind.'),
    };
    final mutationId = field('mutationId', 128);
    if (!RegExp(r'^mobile-tab-agent-[0-9a-f]{32}$').hasMatch(mutationId) ||
        (kind == MobileAgentTerminalKind.installed && id != agentType)) {
      throw const FormatException('Invalid pending Agent launch identity.');
    }
    return MobilePendingAgentOpen(
      MobileAgentTerminalChoice(
        id: id,
        name: name,
        agentType: agentType,
        kind: kind,
      ),
      mutationId,
      restored: true,
    );
  }
}

abstract interface class MobilePendingAgentOpenStorage {
  Future<MobilePendingAgentOpen?> read(MobileAgentOpenScope scope);
  Future<void> write(
    MobileAgentOpenScope scope,
    MobilePendingAgentOpen request,
  );
  Future<void> remove(MobileAgentOpenScope scope);
}

/// Per-scope secure-storage keys cannot collide through a delimiter in IDs.
/// A corrupt/unreadable record fails closed instead of silently losing an
/// uncertain mutation and permitting a duplicate launch.
class LocalPendingAgentOpenStorage implements MobilePendingAgentOpenStorage {
  LocalPendingAgentOpenStorage({FlutterSecureStorage? storage})
    : _storage = storage ?? const FlutterSecureStorage();

  final FlutterSecureStorage _storage;

  String _key(MobileAgentOpenScope scope) =>
      'alera.mobile.pendingAgentOpen.v1.${sha256.convert(utf8.encode(jsonEncode([scope.$1, scope.$2])))}';

  @override
  Future<MobilePendingAgentOpen?> read(MobileAgentOpenScope scope) async {
    final raw = await _storage.read(key: _key(scope));
    if (raw == null) return null;
    if (raw.length > 16 * 1024) {
      throw const FormatException('Pending Agent launch record is too large.');
    }
    return MobilePendingAgentOpen.fromJson(jsonDecode(raw));
  }

  @override
  Future<void> write(
    MobileAgentOpenScope scope,
    MobilePendingAgentOpen request,
  ) {
    final raw = jsonEncode(request.toJson());
    // Apply the same strict validation before committing the write.
    MobilePendingAgentOpen.fromJson(jsonDecode(raw));
    return _storage.write(key: _key(scope), value: raw);
  }

  @override
  Future<void> remove(MobileAgentOpenScope scope) =>
      _storage.delete(key: _key(scope));
}

/// Only one unresolved launch per exact Host/workspace. Serialize all
/// journal operations, and commit the identity before permitting the RPC.
class MobilePendingAgentOpens {
  MobilePendingAgentOpens({this.storage});

  final MobilePendingAgentOpenStorage? storage;
  final _pending = <MobileAgentOpenScope, MobilePendingAgentOpen>{};
  final _loaded = <MobileAgentOpenScope>{};
  Future<void> _tail = Future.value();

  Future<T> _transaction<T>(Future<T> Function() action) {
    final result = _tail.then((_) => action());
    _tail = result.then<void>((_) {}, onError: (Object _, StackTrace _) {});
    return result;
  }

  MobilePendingAgentOpen? pending(MobileAgentOpenScope scope) =>
      _pending[scope];

  Future<void> _ensureLoaded(MobileAgentOpenScope scope) async {
    if (_loaded.contains(scope)) return;
    final restored = await storage?.read(scope);
    if (restored != null) _pending[scope] = restored;
    _loaded.add(scope);
  }

  Future<MobilePendingAgentOpen?> restore(MobileAgentOpenScope scope) =>
      _transaction(() async {
        await _ensureLoaded(scope);
        return _pending[scope];
      });

  Future<bool> begin(
    MobileAgentOpenScope scope,
    MobilePendingAgentOpen request, {
    required bool retry,
  }) => _transaction(() async {
    await _ensureLoaded(scope);
    final current = _pending[scope];
    if (retry ? !identical(current, request) : current != null) return false;
    if (request.running) return false;
    if (!retry) {
      try {
        await storage?.write(scope, request);
      } on Object {
        // A platform write may have succeeded before reporting failure.
        // Reload on the next attempt, and never send the launch now.
        _loaded.remove(scope);
        rethrow;
      }
    }
    request._running = true;
    _pending[scope] = request;
    return true;
  });

  Future<void> finish(
    MobileAgentOpenScope scope,
    MobilePendingAgentOpen request, {
    required bool confirmed,
  }) => _transaction(() async {
    if (!identical(_pending[scope], request)) return;
    request._running = false;
    if (confirmed) {
      await storage?.remove(scope);
      _pending.remove(scope);
    }
  });

  Future<bool> discard(
    MobileAgentOpenScope scope,
    MobilePendingAgentOpen request,
  ) => _transaction(() async {
    if (!identical(_pending[scope], request) || request.running) return false;
    await storage?.remove(scope);
    _pending.remove(scope);
    return true;
  });
}

// One app-level registry. Route disposal does not lose the pending identity;
// the secure journal additionally preserves it across app restarts.
final mobilePendingAgentOpensProvider = Provider<MobilePendingAgentOpens>(
  (ref) => MobilePendingAgentOpens(storage: LocalPendingAgentOpenStorage()),
);
