import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';

typedef MobileLanguageWorkspace = ({String id, String name, String path});
typedef MobileLanguageProvider = ({
  String id,
  String program,
  List<String> arguments,
});
typedef MobileLanguageServerApproval = ({
  String providerId,
  String executable,
  String? nodeEntrypoint,
});

Map<String, Object?> _map(Object? raw) {
  if (raw is! Map) {
    throw const FormatException('Invalid language approval response');
  }
  return Map<String, Object?>.from(raw);
}

String _string(Object? value, {int limit = 4096}) {
  if (value is! String ||
      value.isEmpty ||
      value.length > limit ||
      value.runes.any((rune) => rune < 32 || (rune >= 127 && rune <= 159))) {
    throw const FormatException('Invalid language approval field');
  }
  return value;
}

String _revision(Object? value) {
  final text = _string(value, limit: 36);
  if (!RegExp(r'^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$')
      .hasMatch(text)) {
    throw const FormatException('Invalid language approval revision');
  }
  return text;
}

MobileLanguageServerApproval _server(Object? raw) {
  final value = _map(raw);
  return (
    providerId: _string(value['provider_id'], limit: 128),
    executable: _string(value['executable'], limit: 1024),
    nodeEntrypoint: value['node_entrypoint'] == null
        ? null
        : _string(value['node_entrypoint'], limit: 1024),
  );
}

Map<String, Object?>? _serverJson(MobileLanguageServerApproval? value) =>
    value == null
    ? null
    : {
        'provider_id': value.providerId,
        'executable': value.executable,
        if (value.nodeEntrypoint != null)
          'node_entrypoint': value.nodeEntrypoint,
      };

class MobileLanguageApprovalSnapshot {
  MobileLanguageApprovalSnapshot._({
    required this.workspaceId,
    required this.instanceId,
    required this.root,
    required this.revision,
    required this.catalog,
    required this.servers,
    required this.enabled,
    required this.startupSealed,
    required this.sessionOnly,
    required this.storageAvailable,
  });

  final String workspaceId, instanceId, root, revision;
  final Map<String, List<MobileLanguageProvider>> catalog;
  final Map<String, MobileLanguageServerApproval> servers;
  final Set<String> enabled;
  final bool startupSealed;
  final bool sessionOnly;
  final bool storageAvailable;

  factory MobileLanguageApprovalSnapshot.parse(
    Object? raw,
    String workspaceId,
  ) {
    final value = _map(raw);
    if (value['workspaceId'] != workspaceId ||
        value['sessionOnly'] is! bool ||
        (value['storageAvailable'] is! bool && value['sessionOnly'] != true) ||
        (value['storageAvailable'] != null &&
            value['storageAvailable'] is! bool) ||
        value['startupSealed'] is! bool) {
      throw const FormatException('Language approval scope differs');
    }
    final catalog = <String, List<MobileLanguageProvider>>{};
    final entries = value['catalog'];
    if (entries is! List || entries.isEmpty || entries.length > 32) {
      throw const FormatException('Invalid language provider catalog');
    }
    for (final entry in entries) {
      final language = _map(entry);
      final id = _string(language['language'], limit: 64);
      final providers = language['providers'];
      if (catalog.containsKey(id) ||
          providers is! List ||
          providers.isEmpty ||
          providers.length > 16) {
        throw const FormatException('Invalid language provider catalog');
      }
      final seen = <String>{};
      catalog[id] = List.unmodifiable(
        providers.map((raw) {
          final item = _map(raw);
          final providerId = _string(item['id'], limit: 128);
          final args = item['args'];
          if (!seen.add(providerId) || args is! List || args.length > 16) {
            throw const FormatException('Invalid provider arguments');
          }
          return (
            id: providerId,
            program: _string(item['program'], limit: 128),
            arguments: List<String>.unmodifiable(
              args.map((arg) => _string(arg, limit: 256)),
            ),
          );
        }),
      );
    }
    final servers = <String, MobileLanguageServerApproval>{};
    for (final entry in _map(value['servers']).entries) {
      final server = _server(entry.value);
      if (!(catalog[entry.key]?.any(
            (provider) => provider.id == server.providerId,
          ) ??
          false)) {
        throw const FormatException('Unknown approved provider');
      }
      servers[entry.key] = server;
    }
    final rawEnabled = value['enabledLanguages'];
    if (rawEnabled is! List ||
        rawEnabled.any((item) => !servers.containsKey(item)) ||
        rawEnabled.toSet().length != rawEnabled.length) {
      throw const FormatException('Invalid enabled language list');
    }
    return MobileLanguageApprovalSnapshot._(
      workspaceId: workspaceId,
      instanceId: _string(value['instanceId'], limit: 256),
      root: _string(value['root']),
      revision: _revision(value['revision']),
      catalog: Map.unmodifiable(catalog),
      servers: Map.unmodifiable(servers),
      enabled: Set.unmodifiable(rawEnabled.cast<String>()),
      startupSealed: value['startupSealed'] as bool,
      sessionOnly: value['sessionOnly'] as bool,
      storageAvailable: value['storageAvailable'] as bool? ?? true,
    );
  }

  Map<String, Object?> edit(
    String language,
    MobileLanguageServerApproval? server,
  ) => {
    'workspaceId': workspaceId,
    'instanceId': instanceId,
    'root': root,
    'expectedRevision': revision,
    'language': language,
    'server': _serverJson(server),
  };
}

class MobileLanguageApprovalReview {
  MobileLanguageApprovalReview._(this.snapshot, this.language, this.server);
  final MobileLanguageApprovalSnapshot snapshot;
  final String language;
  final MobileLanguageServerApproval? server;

  factory MobileLanguageApprovalReview.parse(
    Object? raw,
    MobileLanguageApprovalSnapshot snapshot,
    String language,
    MobileLanguageServerApproval? requested,
  ) {
    final value = _map(raw);
    final server = value['server'] == null ? null : _server(value['server']);
    if (value['workspaceId'] != snapshot.workspaceId ||
        value['instanceId'] != snapshot.instanceId ||
        value['root'] != snapshot.root ||
        value['expectedRevision'] != snapshot.revision ||
        value['language'] != language ||
        server?.providerId != requested?.providerId ||
        (server == null) != (requested == null) ||
        (server?.nodeEntrypoint == null) !=
            (requested?.nodeEntrypoint == null)) {
      throw const FormatException('Language approval review differs');
    }
    return MobileLanguageApprovalReview._(snapshot, language, server);
  }
}

/// Narrow local desktop port. No mobile client implements these operations.
class MobileLanguageApprovalPort {
  const MobileLanguageApprovalPort(this.client);
  final RuntimeHostClient client;

  Future<List<MobileLanguageWorkspace>> workspaces() async {
    final raw = await client.runtimeRequest('workspace.listAll');
    if (raw is! List) throw const FormatException('Invalid workspace list');
    final result = <MobileLanguageWorkspace>[];
    final seen = <String>{};
    for (final entry in raw) {
      final workspace = _map(entry);
      if (workspace['status'] != 'active' || workspace['archivedAt'] != null) {
        continue;
      }
      final id = _string(workspace['id'], limit: 256);
      if (!seen.add(id)) {
        throw const FormatException('Duplicate workspace identity');
      }
      result.add((
        id: id,
        name: _string(workspace['name']),
        path: _string(workspace['path']),
      ));
    }
    return List.unmodifiable(result);
  }

  Future<MobileLanguageApprovalSnapshot> snapshot(String workspaceId) async =>
      MobileLanguageApprovalSnapshot.parse(
        await client.runtimeRequest('languageNavigation.local.snapshot', {
          'workspaceId': workspaceId,
        }),
        workspaceId,
      );

  Future<MobileLanguageApprovalReview> review(
    MobileLanguageApprovalSnapshot snapshot,
    String language,
    MobileLanguageServerApproval? server,
  ) async => MobileLanguageApprovalReview.parse(
    await client.runtimeRequest(
      'languageNavigation.local.review',
      snapshot.edit(language, server),
    ),
    snapshot,
    language,
    server,
  );

  Future<MobileLanguageApprovalSnapshot> apply(
    MobileLanguageApprovalReview review,
  ) async {
    final before = review.snapshot;
    final result = MobileLanguageApprovalSnapshot.parse(
      await client.runtimeRequest('languageNavigation.local.apply', {
        ...before.edit(review.language, review.server),
        'confirmed': true,
      }),
      before.workspaceId,
    );
    if (result.instanceId != before.instanceId ||
        result.root != before.root ||
        result.revision == before.revision ||
        result.sessionOnly != before.sessionOnly ||
        !result.storageAvailable ||
        result.servers[review.language] != review.server ||
        result.enabled.contains(review.language) != (review.server != null)) {
      throw const FormatException('Language approval receipt differs');
    }
    return result;
  }
}
