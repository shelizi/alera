import 'dart:convert';
import 'dart:typed_data';

import 'package:alera_mobile/src/core/json_payload_fields.dart';

const int maxMobileWorkspaceFileRangeBytes = 256 * 1024;
const int maxMobileWorkspaceDirectoryPageEntries = 200;

class const MobileWorkspaceContentHit({
  required final String relativePath,
  required final int line,
  required final int column,
  required final String matched,
  required final String before,
  required final String after,
  required final String textSha256,
  final MobileWorkspaceRegexCaptures? captures,
}) {
  factory fromJson(Map<String, Object?> json) {
    final path = json.requiredString('relativePath');
    final line = json['line'];
    final column = json['column'];
    final matched = json.requiredString('matched');
    final before = json['before'];
    final after = json['after'];
    final hash = json.requiredString('textSha256');
    if (path.length > 4096 ||
        path.contains('\\') ||
        path.contains(':') ||
        path.contains('\u0000') ||
        path
            .split('/')
            .any(
              (part) =>
                  part.isEmpty ||
                  part == '.' ||
                  part == '..' ||
                  const {'.git', '.hg', '.svn'}.contains(part.toLowerCase()),
            ) ||
        line is! int ||
        line < 1 ||
        line > 524289 ||
        column is! int ||
        column < 1 ||
        column > 524289 ||
        matched.isEmpty ||
        matched.length > 512 ||
        before is! String ||
        before.length > 96 ||
        after is! String ||
        after.length > 96 ||
        !RegExp(r'^[0-9a-f]{64}$').hasMatch(hash)) {
      throw const FormatException('Invalid workspace search hit');
    }
    return MobileWorkspaceContentHit(
      relativePath: path,
      line: line,
      column: column,
      matched: matched,
      before: before,
      after: after,
      textSha256: hash,
      captures: json['captures'] == null
          ? null
          : MobileWorkspaceRegexCaptures.fromJson(
              asJsonMap(json['captures']),
              matched,
            ),
    );
  }
}

/// Exact capture metadata from a regex-capable Host.
class MobileWorkspaceRegexCaptures {
  MobileWorkspaceRegexCaptures._(this.ranges, this.names);

  final List<(int, int)?> ranges;
  final Map<String, int> names;

  factory MobileWorkspaceRegexCaptures.fromJson(
    Map<String, Object?> json,
    String matched,
  ) {
    final rawRanges = json['ranges'];
    final rawNames = json['names'];
    if (rawRanges is! List ||
        rawRanges.isEmpty ||
        rawRanges.length > 65 ||
        rawNames is! Map ||
        rawNames.length >= rawRanges.length) {
      throw const FormatException('Invalid workspace regex captures');
    }
    bool boundary(int offset) =>
        offset == 0 ||
        offset == matched.length ||
        !(matched.codeUnitAt(offset) >= 0xdc00 &&
            matched.codeUnitAt(offset) <= 0xdfff &&
            matched.codeUnitAt(offset - 1) >= 0xd800 &&
            matched.codeUnitAt(offset - 1) <= 0xdbff);
    final ranges = <(int, int)?>[];
    for (final raw in rawRanges) {
      if (raw == null) {
        ranges.add(null);
        continue;
      }
      if (raw is! List || raw.length != 2 || raw[0] is! int || raw[1] is! int) {
        throw const FormatException('Invalid workspace regex capture range');
      }
      final start = raw[0] as int;
      final end = raw[1] as int;
      if (start < 0 ||
          end < start ||
          end > matched.length ||
          !boundary(start) ||
          !boundary(end)) {
        throw const FormatException('Invalid workspace regex capture range');
      }
      ranges.add((start, end));
    }
    if (ranges.first != (0, matched.length)) {
      throw const FormatException('Invalid workspace regex group zero');
    }
    final names = <String, int>{};
    for (final entry in rawNames.entries) {
      final name = entry.key;
      final index = entry.value;
      if (name is! String ||
          name.isEmpty ||
          name.length > 256 ||
          index is! int ||
          index <= 0 ||
          index >= ranges.length ||
          names.containsValue(index)) {
        throw const FormatException('Invalid workspace regex capture name');
      }
      names[name] = index;
    }
    return MobileWorkspaceRegexCaptures._(
      List.unmodifiable(ranges),
      Map.unmodifiable(names),
    );
  }
}

class const MobileWorkspaceContentSearchResult({
  required final List<MobileWorkspaceContentHit> items,
  required final int scannedFiles,
  required final int skippedFiles,
  required final bool limited,
  final int? readBytes,
  final int? indexSkippedFiles,
  final int omittedMatches = 0,
  final int pathFilteredFiles = 0,
}) {
  factory fromJson(Map<String, Object?> json) {
    final items = json['items'];
    final scanned = json['scannedFiles'];
    final skipped = json['skippedFiles'];
    final limited = json['limited'];
    final readBytes = json['readBytes'];
    final indexSkipped = json['indexSkippedFiles'];
    final omitted = json['omittedMatches'] ?? 0;
    final filtered = json['pathFilteredFiles'] ?? 0;
    if (items is! List ||
        items.length > 200 ||
        scanned is! int ||
        scanned < 0 ||
        scanned > 30000 ||
        skipped is! int ||
        skipped < 0 ||
        skipped > 30000 ||
        limited is! bool) {
      throw const FormatException('Invalid workspace search result');
    }
    if ((readBytes == null) != (indexSkipped == null) ||
        (readBytes != null &&
            (readBytes is! int ||
                readBytes < 0 ||
                readBytes > 256 * 1024 * 1024 ||
                indexSkipped is! int ||
                indexSkipped < 0 ||
                indexSkipped > scanned))) {
      throw const FormatException('Invalid workspace search index statistics');
    }
    if (omitted is! int ||
        omitted < 0 ||
        omitted > 4000 ||
        filtered is! int ||
        filtered < 0 ||
        filtered > 30000) {
      throw const FormatException('Invalid workspace search filter statistics');
    }
    return MobileWorkspaceContentSearchResult(
      items: List.unmodifiable(
        items.map(
          (item) => MobileWorkspaceContentHit.fromJson(asJsonMap(item)),
        ),
      ),
      scannedFiles: scanned,
      skippedFiles: skipped,
      limited: limited,
      readBytes: readBytes as int?,
      indexSkippedFiles: indexSkipped as int?,
      omittedMatches: omitted,
      pathFilteredFiles: filtered,
    );
  }
}

const maxMobileWorkspaceContentCursorMatches = 4000;

class const MobileWorkspaceContentSearchOptions({
  final bool regex = false,
  final bool wholeWord = false,
  final String include = '',
  final String exclude = '',
}) {
  bool get isDefault =>
      !regex && !wholeWord && include.isEmpty && exclude.isEmpty;

  bool get validPaths => [include, exclude].every(
    (value) =>
        value.length <= 1024 &&
        !value.codeUnits.any(
          (unit) => unit < 32 || (unit >= 127 && unit <= 159),
        ),
  );

  Map<String, Object?> toJson() => {
    'regex': regex,
    'wholeWord': wholeWord,
    'include': include,
    'exclude': exclude,
  };

  bool matchesEcho(Object? value) {
    final expected = toJson();
    return value is Map &&
        value.length == expected.length &&
        expected.entries.every((entry) => value[entry.key] == entry.value);
  }
}

class const MobileWorkspaceContentCursorSession({
  required final String id,
  required final String workspaceId,
}) {
  factory fromJson(Map<String, Object?> json) {
    final id = json.requiredString('sessionId');
    if (!RegExp(
      r'^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$',
    ).hasMatch(id)) {
      throw const FormatException('Invalid content cursor session');
    }
    return MobileWorkspaceContentCursorSession(
      id: id,
      workspaceId: json.requiredString('workspaceId'),
    );
  }
}

class const MobileWorkspaceContentCursorPage({
  required final MobileWorkspaceContentSearchResult result,
  required final int totalMatches,
  required final bool done,
}) {
  factory fromJson(Map<String, Object?> json) {
    final result = MobileWorkspaceContentSearchResult.fromJson(json);
    final total = json['totalMatches'];
    final done = json['done'];
    if (result.items.length > 64 ||
        total is! int ||
        total < result.items.length ||
        total > maxMobileWorkspaceContentCursorMatches ||
        done is! bool ||
        (result.limited && !done)) {
      throw const FormatException('Invalid content cursor page');
    }
    return MobileWorkspaceContentCursorPage(
      result: result,
      totalMatches: total,
      done: done,
    );
  }
}

const int maxMobileWorkspaceRegularRenameBytes = 64 * 1024 * 1024;

const int maxMobileWorkspaceDirectoryRelocateEntries = 4096;
const int maxMobileWorkspaceDirectoryCopyBytes = 256 * 1024 * 1024;

class const MobileWorkspaceDirectoryRelocationReview({
  required final String workspaceId,
  required final String relativePath,
  required final String destination,
  required final int entryCount,
  required final String token,
  final int? totalBytes,
}) {
  factory fromJson(Map<String, Object?> json) {
    final count = json['entryCount'];
    final token = json.requiredString('token');
    final destination = json['destination'];
    final bytes = json['totalBytes'];
    if (count is! int || count < 0 || count > maxMobileWorkspaceDirectoryRelocateEntries ||
        destination is! String || !RegExp(r'^[a-f0-9]{64}$').hasMatch(token) ||
        (bytes != null && (bytes is! int || bytes < 0 || bytes > maxMobileWorkspaceDirectoryCopyBytes))) {
      throw const FormatException('Invalid directory operation review.');
    }
    return MobileWorkspaceDirectoryRelocationReview(
      workspaceId: json.requiredString('workspaceId'),
      relativePath: json.requiredString('relativePath'),
      destination: destination,
      entryCount: count,
      token: token,
      totalBytes: bytes as int?,
    );
  }
}

class const MobileWorkspaceRegularMoveSource({
  required final String workspaceId,
  required final String relativePath,
  required final int sizeBytes,
  required final String token,
  final String? sha256,
}) {
  factory fromJson(Map<String, Object?> json) {
    final sourceSha256 = json['sha256'];
    if (sourceSha256 != null &&
        (sourceSha256 is! String ||
            !RegExp(r'^[a-f0-9]{64}$').hasMatch(sourceSha256))) {
      throw const FormatException('Invalid regular file source digest.');
    }
    final size = json['sizeBytes'];
    final token = json.requiredString('token');
    if (size is! int || size < 0 ||
        size > maxMobileWorkspaceRegularRenameBytes ||
        !RegExp(r'^[a-f0-9]{64}$').hasMatch(token)) {
      throw const FormatException('Invalid regular file move selection.');
    }
    return MobileWorkspaceRegularMoveSource(
      workspaceId: json.requiredString('workspaceId'),
      relativePath: json.requiredString('relativePath'),
      sha256: sourceSha256 as String?,
      sizeBytes: size,
      token: token,
    );
  }
}

class const MobileWorkspaceRegularRenameReview({
  required final String workspaceId,
  required final String relativePath,
  required final String destination,
  required final int sizeBytes,
  required final String token,
}) {
  factory fromJson(Map<String, Object?> json) {
    final size = json['sizeBytes'];
    final token = json.requiredString('token');
    if (size is! int || size < 0 ||
        size > maxMobileWorkspaceRegularRenameBytes ||
        !RegExp(r'^[a-f0-9]{64}$').hasMatch(token)) {
      throw const FormatException('Invalid regular file rename review.');
    }
    return MobileWorkspaceRegularRenameReview(
      workspaceId: json.requiredString('workspaceId'),
      relativePath: json.requiredString('relativePath'),
      destination: json.requiredString('destination'),
      sizeBytes: size,
      token: token,
    );
  }
}

class const MobileWorkspaceTextSaveResult({
  required final String relativePath,
  required final String sha256,
  required final int sizeBytes,
}) {
  factory fromJson(Map<String, Object?> json) => MobileWorkspaceTextSaveResult(
    relativePath: json.requiredString('relativePath'),
    sha256: json.requiredString('sha256'),
    sizeBytes: json['sizeBytes'] is int ? json['sizeBytes']! as int : 0,
  );
}

class const MobileWorkspaceNativeTrashReview({
  required final String workspaceId,
  required final String relativePath,
  required final bool isDirectory,
  required final int entryCount,
  required final int sizeBytes,
  required final String sha256,
  required final String token,
}) {
  factory fromJson(Map<String, Object?> json) {
    final count = json['entryCount'];
    final bytes = json['sizeBytes'];
    final directory = json['isDirectory'];
    final sha = json.requiredString('sha256');
    final token = json.requiredString('token');
    final digest = RegExp(r'^[a-f0-9]{64}$');
    if (directory is! bool || count is! int || count < 0 ||
        count > maxMobileWorkspaceDirectoryRelocateEntries ||
        bytes is! int || bytes < 0 || bytes > maxMobileWorkspaceDirectoryCopyBytes ||
        (!directory && (count != 1 || bytes > maxMobileWorkspaceRegularRenameBytes)) ||
        !digest.hasMatch(sha) || !digest.hasMatch(token)) {
      throw const FormatException('Invalid native recovery review.');
    }
    return MobileWorkspaceNativeTrashReview(
      workspaceId: json.requiredString('workspaceId'),
      relativePath: json.requiredString('relativePath'),
      isDirectory: directory, entryCount: count, sizeBytes: bytes,
      sha256: sha, token: token,
    );
  }
}

class const MobileWorkspaceTrashEntry({
  required final String id,
  required final String relativePath,
  required final String sha256,
  required final int sizeBytes,
  required final int deletedAtMs,
  final bool isDirectory = false,
  final int entryCount = 1,
  final String storage = 'text',
  final bool copyBased = false,
  final bool sourceCleanupPending = false,
  final String? quarantineRelativePath,
}) {
  bool get isNative => storage == 'native';

  factory fromJson(Map<String, Object?> json) => MobileWorkspaceTrashEntry(
    id: json.requiredString('id'),
    relativePath: json.requiredString('relativePath'),
    sha256: json.requiredString('sha256'),
    sizeBytes: json['sizeBytes'] is int ? json['sizeBytes']! as int : 0,
    deletedAtMs: json['deletedAtMs'] is int ? json['deletedAtMs']! as int : 0,
    isDirectory: json['isDirectory'] == true,
    entryCount: json['entryCount'] is int ? json['entryCount']! as int : 1,
    storage: json['storage'] == 'native' ? 'native' : 'text',
    copyBased: json['copyBased'] == true,
    sourceCleanupPending: json['sourceCleanupPending'] == true,
    quarantineRelativePath: json['quarantineRelativePath'] is String
        ? json['quarantineRelativePath']! as String : null,
  );
}

class const MobileWorkspaceTrashList({
  required final List<MobileWorkspaceTrashEntry> items,
  required final int limit,
  required final int capacityBytes,
}) {
  factory fromJson(Map<String, Object?> json) => MobileWorkspaceTrashList(
    items: <MobileWorkspaceTrashEntry>[
      for (final item in json['items'] as List<Object?>? ?? const <Object?>[])
        if (item is Map) MobileWorkspaceTrashEntry.fromJson(asJsonMap(item)),
    ],
    limit: json['limit'] is int ? json['limit']! as int : 64,
    capacityBytes: json['capacityBytes'] is int
        ? json['capacityBytes']! as int
        : 16 * 1024 * 1024,
  );
}

enum MobileWorkspaceDirectorySort { name, size, extension, modified }

enum MobileWorkspaceDirectoryKind { all, folders, files }

/// A server-side view of a single directory, applied before pagination.
class MobileWorkspaceDirectoryView {
  const MobileWorkspaceDirectoryView({
    this.sort = MobileWorkspaceDirectorySort.name,
    this.descending = false,
    this.foldersFirst = true,
    this.kind = MobileWorkspaceDirectoryKind.all,
    this.nameContains = '',
    this.extension = '',
  });

  final MobileWorkspaceDirectorySort sort;
  final bool descending;
  final bool foldersFirst;
  final MobileWorkspaceDirectoryKind kind;
  final String nameContains;
  final String extension;

  bool get valid =>
      utf8.encode(nameContains).length <= 256 &&
      !RegExp(r'[\x00-\x1f\x7f-\x9f/\\]').hasMatch(nameContains) &&
      utf8.encode(extension).length <= 64 &&
      !extension.startsWith('.') && !extension.endsWith('.') &&
      !extension.contains('..') &&
      RegExp(r'^[\p{L}\p{N}_.-]*$', unicode: true).hasMatch(extension) &&
      (extension.isEmpty || kind != MobileWorkspaceDirectoryKind.folders);

  bool get hasFilter => kind != MobileWorkspaceDirectoryKind.all ||
      nameContains.isNotEmpty || extension.isNotEmpty;

  bool get isDefault => sort == MobileWorkspaceDirectorySort.name &&
      !descending && foldersFirst && !hasFilter;

  Map<String, Object> toJson() => {
    'sort': sort.name, 'descending': descending, 'foldersFirst': foldersFirst,
    'kind': kind.name, 'nameContains': nameContains, 'extension': extension,
  };

  bool matchesEcho(Object? raw) {
    final expected = toJson();
    return raw is Map && raw.length == expected.length &&
        expected.entries.every((entry) => raw[entry.key] == entry.value);
  }

  bool matchesEntry(MobileWorkspaceDirectoryEntry entry) {
    final name = entry.name.toLowerCase();
    final suffix = '.${extension.toLowerCase()}';
    return (kind != MobileWorkspaceDirectoryKind.folders || entry.isDirectory) &&
        (kind != MobileWorkspaceDirectoryKind.files || !entry.isDirectory) &&
        name.contains(nameContains.toLowerCase()) &&
        (extension.isEmpty || (!entry.isDirectory && name.endsWith(suffix) && name.length > suffix.length));
  }
}

class const MobileWorkspaceDirectoryEntry({
  required final String name,
  required final String relativePath,
  required final bool isDirectory,
  required final int sizeBytes,
  final int? modifiedAtMs,
}) {
  factory fromJson(Map<String, Object?> json) => MobileWorkspaceDirectoryEntry(
    name: json.requiredString('name'),
    relativePath: json.requiredString('relativePath'),
    isDirectory: json['isDirectory'] == true,
    sizeBytes: json['sizeBytes'] is int ? json['sizeBytes']! as int : 0,
    modifiedAtMs: json['modifiedAtMs'] is int &&
            (json['modifiedAtMs']! as int) >= 0 &&
            (json['modifiedAtMs']! as int) <= 8640000000000000
        ? json['modifiedAtMs']! as int : null,
  );
}

class const MobileWorkspaceDirectoryPage({
  required final List<MobileWorkspaceDirectoryEntry> items,
  required final int nextOffset,
  required final bool hasMore,
}) {
  factory fromJson(Map<String, Object?> json) => MobileWorkspaceDirectoryPage(
    items: <MobileWorkspaceDirectoryEntry>[
      for (final item in json['items'] as List<Object?>? ?? const <Object?>[])
        if (item is Map)
          MobileWorkspaceDirectoryEntry.fromJson(asJsonMap(item)),
    ],
    nextOffset: json['nextOffset'] is int ? json['nextOffset']! as int : 0,
    hasMore: json['hasMore'] == true,
  );
}

const int maxMobileFilenameCursorPageEntries = 50;

/// Unlike the legacy folder page, a cursor page contains entries from
/// different directories and must authenticate its entire search scope.
class const MobileWorkspaceFilenameCursorPage({
  required final String sessionId,
  required final String workspaceId,
  required final String query,
  required final bool showHidden,
  required final int page,
  required final bool hasMore,
  required final int scannedDirectories,
  required final int scannedEntries,
  required final List<MobileWorkspaceDirectoryEntry> items,
}) {
  factory fromJson(Map<String, Object?> json) {
    final id = json['sessionId'];
    final workspace = json['workspaceId'];
    final query = json['query'];
    final hidden = json['showHidden'];
    final page = json['page'];
    final more = json['hasMore'];
    final directories = json['scannedDirectories'];
    final scanned = json['scannedEntries'];
    final rows = json['items'];
    if (id is! String ||
        !RegExp(r'^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$').hasMatch(id) ||
        workspace is! String || workspace.isEmpty ||
        query is! String || !validMobileFilenameCursorQuery(query) ||
        hidden is! bool || page is! int || page < 0 || page > 0xfffffffe ||
        more is! bool || directories is! int || directories < 0 ||
        scanned is! int || scanned < 0 ||
        rows is! List || rows.length > maxMobileFilenameCursorPageEntries ||
        scanned < rows.length) {
      throw const FormatException('Invalid filename search page');
    }
    final paths = <String>{};
    final items = <MobileWorkspaceDirectoryEntry>[];
    for (final row in rows) {
      if (row is! Map) {
        throw const FormatException('Invalid filename search entry');
      }
      final entry = asJsonMap(row);
      final path = entry['relativePath'];
      final name = entry['name'];
      final size = entry['sizeBytes'];
      final modified = entry['modifiedAtMs'];
      final directory = entry['isDirectory'];
      if (path is! String || path.length > 4096 ||
          path.contains('\\') || path.contains(':') ||
          RegExp(r'[\x00-\x1f\x7f-\x9f]').hasMatch(path) ||
          path.split('/').any((part) =>
              part.isEmpty || part == '.' || part == '..' ||
              const {'.git', '.hg', '.svn'}.contains(part.toLowerCase())) ||
          name is! String || path.split('/').last != name ||
          !name.toLowerCase().contains(query.toLowerCase()) ||
          directory is! bool || size is! int || size < 0 ||
          (modified != null &&
              (modified is! int || modified < 0 || modified > 8640000000000000)) ||
          !paths.add(path)) {
        throw const FormatException('Invalid filename search entry');
      }
      items.add(MobileWorkspaceDirectoryEntry.fromJson(entry));
    }
    return MobileWorkspaceFilenameCursorPage(
      sessionId: id, workspaceId: workspace, query: query, showHidden: hidden,
      page: page, hasMore: more, scannedDirectories: directories,
      scannedEntries: scanned, items: List.unmodifiable(items),
    );
  }
}

bool validMobileFilenameCursorQuery(String query) =>
    query.isNotEmpty && utf8.encode(query).length <= 256 &&
    !RegExp(r'[\x00-\x1f\x7f-\x9f/\\]').hasMatch(query);

const int maxMobileWorkspacePreviewBytes = 32 * 1024 * 1024;
const int maxMobileWorkspaceShareBytes = 256 * 1024 * 1024;
const int maxPromptFileBytes = 32 * 1024 * 1024;
const int maxPromptFileChunkBytes = 256 * 1024;

class const MobileWorkspaceQuickOpenSession({
  required final String id,
  required final int indexedFileCount,
}) {
  factory fromJson(Map<String, Object?> json) =>
      MobileWorkspaceQuickOpenSession(
        id: json.requiredString('sessionId'),
        indexedFileCount: json['indexedFileCount'] is int
            ? json['indexedFileCount']! as int
            : 0,
      );
}

class const MobileWorkspaceQuickOpenMatch({
  required final String relativePath,
  required final int score,
}) {
  factory fromJson(Map<String, Object?> json) => MobileWorkspaceQuickOpenMatch(
    relativePath: json.requiredString('relativePath'),
    score: json['score'] is int ? json['score']! as int : 0,
  );
}

class const MobileCodexSavedPrompt({
  required final String name,
  required final String description,
  required final String body,
  required final String scope,
  final String? argumentHint,
}) {
  factory fromJson(Map<String, Object?> json) => MobileCodexSavedPrompt(
    name: json.requiredString('name'),
    description: json.requiredString('description'),
    body: json['body'] is String
        ? json['body']! as String
        : throw const FormatException('body is required'),
    scope: json.requiredString('scope'),
    argumentHint: json.optionalString('argumentHint'),
  );
}

const int maxHostImagePreviewSourceBytes = 32 * 1024 * 1024;
const int maxHostImageThumbnailBytes = 160 * 1024;
const int maxHostImagePreviewBytes = 384 * 1024;

class const MobileWorkspaceImageReceipt({
  required final Uint8List bytes,
  required final int width,
  required final int height,
  required final int previewWidth,
  required final int previewHeight,
  required final String mimeType,
}) {
  static MobileWorkspaceImageReceipt checked(
    Map<String, Object?> json, String workspaceId,
    MobileWorkspaceDirectoryEntry entry, int maxEdge,
  ) {
    int positive(String key, int max) {
      final value = json[key];
      if (value is! int || value <= 0 || value > max) {
        throw const FormatException('Invalid image preview dimensions.');
      }
      return value;
    }
    final width = positive('width', 16384);
    final height = positive('height', 16384);
    final previewWidth = positive('previewWidth', maxEdge);
    final previewHeight = positive('previewHeight', maxEdge);
    final mime = switch (entry.relativePath.split('.').last.toLowerCase()) {
      'png' => 'image/png',
      'jpg' || 'jpeg' => 'image/jpeg',
      'gif' => 'image/gif',
      'webp' => 'image/webp',
      _ => '',
    };
    final stamp = json['modifiedAtMs'];
    if (json['workspaceId'] != workspaceId ||
        json['relativePath'] != entry.relativePath ||
        json['sizeBytes'] != entry.sizeBytes ||
        (stamp != null && (stamp is! int || stamp < 0 || stamp > 8640000000000000)) ||
        (entry.modifiedAtMs != null && stamp != entry.modifiedAtMs) ||
        mime.isEmpty || json['mimeType'] != mime ||
        json['previewMimeType'] != 'image/png' ||
        width * height > 40000000 ||
        previewWidth > width || previewHeight > height) {
      throw const FormatException('Image preview response identity mismatch.');
    }
    final maxBytes = maxEdge == 192 ? maxHostImageThumbnailBytes : maxHostImagePreviewBytes;
    final encoded = json['bytesBase64'];
    if (encoded is! String || encoded.isEmpty || encoded.length > ((maxBytes + 2) ~/ 3) * 4) {
      throw const FormatException('Image preview exceeds transfer limit.');
    }
    final bytes = base64Decode(encoded);
    const header = [137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82];
    if (bytes.length < 33 || bytes.length > maxBytes ||
        List.generate(header.length, (i) => bytes[i] == header[i]).contains(false)) {
      throw const FormatException('Invalid image preview PNG.');
    }
    final data = ByteData.sublistView(bytes);
    if (data.getUint32(16) != previewWidth || data.getUint32(20) != previewHeight ||
        bytes[24] != 8 || bytes[25] != 6) {
      throw const FormatException('Image preview PNG dimensions or color type mismatch.');
    }
    return MobileWorkspaceImageReceipt(bytes: bytes, width: width, height: height,
      previewWidth: previewWidth, previewHeight: previewHeight, mimeType: mime);
  }
}

const int maxHostMediaPreviewSourceBytes = 1024 * 1024 * 1024;
const int maxHostMediaDurationMs = 365 * 24 * 60 * 60 * 1000;

String formatWorkspaceMediaDuration(int milliseconds) {
  final seconds = milliseconds ~/ 1000;
  final minutes = seconds ~/ 60;
  final tail = (seconds % 60).toString().padLeft(2, '0');
  return minutes >= 60
      ? '${minutes ~/ 60}:${(minutes % 60).toString().padLeft(2, '0')}:$tail'
      : '$minutes:$tail';
}

String? workspaceMediaPreviewMime(String path) => switch (path.split('.').last.toLowerCase()) {
  'mp4' => 'video/mp4',
  'webm' => 'video/webm',
  'mp3' => 'audio/mpeg',
  'm4a' => 'audio/mp4',
  'wav' => 'audio/wav',
  'ogg' => 'audio/ogg',
  'flac' => 'audio/flac',
  _ => null,
};

bool canRequestWorkspaceMediaPreview(
  MobileWorkspaceDirectoryEntry entry, int edge,
) {
  final path = entry.relativePath;
  final mime = workspaceMediaPreviewMime(path);
  return !entry.isDirectory && entry.sizeBytes > 0 &&
      entry.sizeBytes <= maxHostMediaPreviewSourceBytes &&
      path.length <= 4096 && !path.contains(r'\') && !path.contains(':') &&
      !path.codeUnits.any((unit) => unit < 32 || unit == 127) &&
      !path.split('/').any((part) => part.isEmpty || part == '.' || part == '..' ||
        const {'.git', '.hg', '.svn'}.contains(part.toLowerCase())) &&
      path.split('/').last.contains('.') && mime != null &&
      (edge == 0 || (mime.startsWith('video/') && (edge == 192 || edge == 384)));
}

class const MobileWorkspaceMediaFrame({
  required final Uint8List bytes,
  required final int width,
  required final int height,
});

class const MobileWorkspaceMediaReceipt({
  required final String mimeType,
  final int? durationMs,
  final int? width,
  final int? height,
  final String? videoCodec,
  final String? audioCodec,
  final int? sampleRate,
  final int? channels,
  final MobileWorkspaceMediaFrame? thumbnail,
}) {
  bool get isVideo => mimeType.startsWith('video/');

  static MobileWorkspaceMediaReceipt checked(
    Map<String, Object?> json, String workspaceId,
    MobileWorkspaceDirectoryEntry entry, int maxEdge,
  ) {
    Never invalid() => throw const FormatException('Invalid media preview receipt.');
    if (!canRequestWorkspaceMediaPreview(entry, maxEdge)) invalid();
    int? bounded(String key, int min, int max) {
      final value = json[key];
      if (value == null) return null;
      if (value is! int || value < min || value > max) invalid();
      return value;
    }
    String? codec(String key) {
      final value = json[key];
      if (value == null) return null;
      if (value is! String || !RegExp(r'^[a-z0-9_-]{1,64}$').hasMatch(value)) invalid();
      return value;
    }
    final mime = workspaceMediaPreviewMime(entry.relativePath)!;
    final video = mime.startsWith('video/');
    final stamp = json['modifiedAtMs'];
    if (json['workspaceId'] != workspaceId ||
        json['relativePath'] != entry.relativePath ||
        json['sizeBytes'] != entry.sizeBytes ||
        json['mimeType'] != mime ||
        (stamp != null && (stamp is! int || stamp < 0 || stamp > 8640000000000000)) ||
        (entry.modifiedAtMs != null && stamp != entry.modifiedAtMs)) {
      invalid();
    }
    final width = bounded('width', 1, 16384);
    final height = bounded('height', 1, 16384);
    final videoCodec = codec('videoCodec');
    if (video) {
      if (width == null || height == null || width * height > 40000000) invalid();
    } else if (width != null || height != null || videoCodec != null) {
      invalid();
    }
    MobileWorkspaceMediaFrame? thumbnail;
    final frame = json['thumbnail'];
    if (frame != null) {
      if (!video || maxEdge == 0 || frame is! Map) invalid();
      final w = frame['previewWidth'];
      final h = frame['previewHeight'];
      final encoded = frame['bytesBase64'];
      final budget = maxEdge == 192 ? maxHostImageThumbnailBytes : maxHostImagePreviewBytes;
      if (w is! int || h is! int || w <= 0 || h <= 0 ||
          w > maxEdge || h > maxEdge || w > width! || h > height! ||
          frame['previewMimeType'] != 'image/png' ||
          encoded is! String || encoded.isEmpty ||
          encoded.length > ((budget + 2) ~/ 3) * 4) {
        invalid();
      }
      final bytes = base64Decode(encoded);
      const header = [137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82];
      if (bytes.length < 33 || bytes.length > budget ||
          List.generate(header.length, (i) => bytes[i] == header[i]).contains(false)) {
        invalid();
      }
      final data = ByteData.sublistView(bytes);
      if (data.getUint32(16) != w || data.getUint32(20) != h ||
          bytes[24] != 8 || bytes[25] != 6) {
        invalid();
      }
      thumbnail = MobileWorkspaceMediaFrame(bytes: bytes, width: w, height: h);
    }
    return MobileWorkspaceMediaReceipt(
      mimeType: mime, width: width, height: height, videoCodec: videoCodec,
      audioCodec: codec('audioCodec'),
      durationMs: bounded('durationMs', 0, maxHostMediaDurationMs),
      sampleRate: bounded('sampleRate', 1, 768000),
      channels: bounded('channels', 1, 64), thumbnail: thumbnail,
    );
  }
}

class const MobileWorkspaceFileRange({
  required final String relativePath,
  required final int offset,
  required final int nextOffset,
  required final int totalBytes,
  required final String mimeType,
  required final bool isText,
  required final List<int> bytes,
});

enum MobileGitDiffArea {
  untracked('Untracked'),
  unstaged('Unstaged'),
  staged('Staged');

  MobileGitDiffArea(this.label);
  final String label;
}

class const MobileWorkspaceFileDiff({
  required final String relativePath,
  required final String patch,
  required final bool truncated,
  final bool fullContext = false,
  final String? area,
}) {
  factory fromJson(Map<String, Object?> json) => MobileWorkspaceFileDiff(
    relativePath: json.requiredString('relativePath'),
    patch: json['patch'] as String? ?? '',
    truncated: json['truncated'] == true,
    fullContext: json['fullContext'] == true,
    area: json.optionalString('area'),
  );
}

class const MobileWorkspaceGitStatusEntry({
  required final String relativePath,
  required final String status,
  final bool staged = false,
  final bool unstaged = false,
  final bool untracked = false,
}) {
  factory fromJson(Map<String, Object?> json) => MobileWorkspaceGitStatusEntry(
    relativePath: json.requiredString('relativePath'),
    status: json['status'] as String? ?? 'modified',
    staged: json['staged'] == true,
    unstaged: json['unstaged'] == true,
    untracked: json['untracked'] == true,
  );
}

class const MobileWorkspaceGitCommit({
  required final String id,
  required final String summary,
  required final String message,
  required final String author,
  required final int timestamp,
  required final List<String> parents,
}) {
  factory fromJson(Map<String, Object?> json) => MobileWorkspaceGitCommit(
    id: json.requiredString('id'),
    summary: json['summary'] as String? ?? '',
    message: json['message'] as String? ?? '',
    author: json['author'] as String? ?? '',
    timestamp: json['timestamp'] is int ? json['timestamp']! as int : 0,
    parents: List<String>.unmodifiable([
      for (final parent
          in json['parents'] as List<Object?>? ?? const <Object?>[])
        if (parent is String) parent,
    ]),
  );
}

enum MobileGitBranchScope {
  head('head', 'Current HEAD'),
  all('all', 'All branches'),
  local('local', 'Local branches'),
  remote('remote', 'Remote branches'),
  favorites('favorites', 'Favorite branches');

  MobileGitBranchScope(this.wireName, this.label);
  final String wireName;
  final String label;
}

class const MobileWorkspaceGitRef({
  required final String name,
  required final String commitId,
  required final bool remote,
  final bool favorite = false,
}) {
  factory fromJson(Map<String, Object?> json) => MobileWorkspaceGitRef(
    name: json.requiredString('name'),
    commitId: json.requiredString('commitId'),
    remote: json['remote'] == true,
    favorite: json['favorite'] == true,
  );
}

class const MobileGitSelectedBranch({
  required final String name,
  required final bool remote,
}) {
  factory fromJson(Map<String, Object?> json) => MobileGitSelectedBranch(
    name: json.requiredString('name'),
    remote: json['remote'] == true,
  );

  bool matches(MobileGitSelectedBranch? other) =>
      other != null && name == other.name && remote == other.remote;

  Map<String, Object?> toJson() => {'name': name, 'remote': remote};
}

class const MobileGitSelectedTag({
  required final String name,
  required final String objectOid,
  required final String commitOid,
}) {
  factory fromJson(Map<String, Object?> json) {
    final tag = MobileGitSelectedTag(
      name: json.requiredString('name'),
      objectOid: json.requiredString('objectOid'),
      commitOid: json.requiredString('commitOid'),
    );
    if (tag.name.isEmpty ||
        tag.name.length > 255 ||
        !RegExp(r'^[0-9a-f]{40}$').hasMatch(tag.objectOid) ||
        !RegExp(r'^[0-9a-f]{40}$').hasMatch(tag.commitOid)) {
      throw const FormatException('Invalid Git tag selection');
    }
    return tag;
  }
  bool matches(MobileGitSelectedTag? other) =>
      other != null &&
      name == other.name &&
      objectOid == other.objectOid &&
      commitOid == other.commitOid;
  Map<String, Object?> toJson() => {
    'name': name,
    'objectOid': objectOid,
    'commitOid': commitOid,
  };
}

bool sameMobileGitTag(
  MobileGitSelectedTag? left,
  MobileGitSelectedTag? right,
) => left == null ? right == null : left.matches(right);

class const MobileGitHistoryCursor({
  required final int offset,
  required final String fingerprint,
}) {
  factory fromJson(Map<String, Object?> json) {
    final offset = json['offset'];
    final fingerprint = json['fingerprint'];
    if (offset is! int ||
        offset <= 0 ||
        offset >= 1000 ||
        fingerprint is! String ||
        fingerprint.length != 64 ||
        RegExp(r'[^0-9a-f]').hasMatch(fingerprint)) {
      throw const FormatException('Invalid Git history cursor.');
    }
    return MobileGitHistoryCursor(offset: offset, fingerprint: fingerprint);
  }

  Map<String, Object?> toJson() => {
    'offset': offset,
    'fingerprint': fingerprint,
  };
}

bool sameMobileGitBranch(
  MobileGitSelectedBranch? left,
  MobileGitSelectedBranch? right,
) => left == null ? right == null : left.matches(right);

/// Host proof for all previously loaded commit IDs in traversal order.
/// Unlike a pagination cursor, the proof also covers a completed history.
class MobileGitHistorySnapshot {
  const MobileGitHistorySnapshot({
    required this.count,
    required this.rootsFingerprint,
    required this.fingerprint,
  });

  final int count;
  final String rootsFingerprint;
  final String fingerprint;

  factory MobileGitHistorySnapshot.fromJson(Map<String, Object?> json) {
    final count = json['count'];
    final roots = json['rootsFingerprint'];
    final fingerprint = json['fingerprint'];
    final hex = RegExp(r'^[0-9a-f]{64}$');
    if (count is! int ||
        count < 1 ||
        count > 1000 ||
        roots is! String ||
        !hex.hasMatch(roots) ||
        fingerprint is! String ||
        !hex.hasMatch(fingerprint)) {
      throw const FormatException('Invalid Git history snapshot.');
    }
    return MobileGitHistorySnapshot(
      count: count,
      rootsFingerprint: roots,
      fingerprint: fingerprint,
    );
  }

  bool matches(MobileGitHistorySnapshot? other) =>
      other != null &&
      count == other.count &&
      rootsFingerprint == other.rootsFingerprint &&
      fingerprint == other.fingerprint;

  Map<String, Object?> toJson() => {
    'count': count,
    'rootsFingerprint': rootsFingerprint,
    'fingerprint': fingerprint,
  };
}

class const MobileWorkspaceGitHistory({
  required final String branch,
  required final List<MobileWorkspaceGitCommit> commits,
  final String branchScope = 'head',
  final List<MobileWorkspaceGitRef> refs = const [],
  final bool? truncated,
  final bool paged = false,
  final MobileGitSelectedBranch? selectedBranch,
  final MobileGitSelectedTag? selectedTag,
  final MobileGitHistoryCursor? nextCursor,
  final MobileGitHistorySnapshot? snapshot,
  final bool unchanged = false,
  final bool detachedHead = false,
  final bool checkoutSupported = false,
}) {
  factory fromJson(Map<String, Object?> json) => MobileWorkspaceGitHistory(
    branch: json['branch'] as String? ?? 'HEAD',
    detachedHead: json['detachedHead'] == true,
    checkoutSupported: json['checkoutSupported'] == true,
    branchScope: json['branchScope'] as String? ?? 'head',
    refs: [
      for (final item in json['refs'] as List<Object?>? ?? const [])
        if (item is Map) MobileWorkspaceGitRef.fromJson(asJsonMap(item)),
    ],
    truncated: json['truncated'] as bool?,
    paged: json['paged'] == true,
    selectedBranch: json['selectedBranch'] == null
        ? null
        : MobileGitSelectedBranch.fromJson(asJsonMap(json['selectedBranch'])),
    selectedTag: json['selectedTag'] == null
        ? null
        : MobileGitSelectedTag.fromJson(asJsonMap(json['selectedTag'])),
    nextCursor: json['nextCursor'] == null
        ? null
        : MobileGitHistoryCursor.fromJson(asJsonMap(json['nextCursor'])),
    snapshot: json['snapshot'] == null
        ? null
        : MobileGitHistorySnapshot.fromJson(asJsonMap(json['snapshot'])),
    unchanged: json['unchanged'] == true,
    commits: List<MobileWorkspaceGitCommit>.unmodifiable([
      for (final item in json['commits'] as List<Object?>? ?? const <Object?>[])
        if (item is Map) MobileWorkspaceGitCommit.fromJson(asJsonMap(item)),
    ]),
  );
}

/// Retain all prior rows, including their ordering, on a verified next page.
MobileWorkspaceGitHistory appendMobileGitHistoryPage(
  MobileWorkspaceGitHistory previous,
  MobileWorkspaceGitHistory page,
) {
  final cursor = previous.nextCursor;
  if (!previous.paged ||
      !page.paged ||
      previous.unchanged ||
      page.unchanged ||
      cursor == null ||
      cursor.offset != previous.commits.length ||
      previous.branchScope != page.branchScope ||
      !sameMobileGitBranch(previous.selectedBranch, page.selectedBranch) ||
      !sameMobileGitTag(previous.selectedTag, page.selectedTag) ||
      page.commits.isEmpty) {
    throw StateError('Git history page does not match the current view.');
  }
  final combined = [...previous.commits, ...page.commits];
  if (combined.length > 1000 ||
      combined.map((commit) => commit.id).toSet().length != combined.length ||
      (page.snapshot != null && page.snapshot!.count != combined.length) ||
      (previous.snapshot != null &&
          page.snapshot != null &&
          previous.snapshot!.rootsFingerprint !=
              page.snapshot!.rootsFingerprint) ||
      (page.nextCursor != null && page.nextCursor!.offset != combined.length)) {
    throw StateError(
      'Git history page contains duplicate or inconsistent commits.',
    );
  }
  return MobileWorkspaceGitHistory(
    branch: page.branch,
    detachedHead: page.detachedHead,
    checkoutSupported: page.checkoutSupported,
    commits: List.unmodifiable(combined),
    branchScope: page.branchScope,
    refs: page.refs,
    truncated: page.truncated,
    paged: true,
    selectedBranch: page.selectedBranch,
    selectedTag: page.selectedTag,
    nextCursor: page.nextCursor,
    snapshot: page.snapshot,
  );
}

/// Reconstruct a full display snapshot only from an exact fresh Host receipt.
/// Never expose a metadata-only response as an empty commit list or accept
/// a mismatched count, scope, cursor or traversal fingerprint.
MobileWorkspaceGitHistory confirmMobileGitHistorySnapshot(
  MobileWorkspaceGitHistory previous,
  MobileWorkspaceGitHistory receipt,
) {
  final known = previous.snapshot;
  final oldCursor = previous.nextCursor;
  final cursor = receipt.nextCursor;
  if (known == null ||
      !previous.paged ||
      previous.unchanged ||
      !receipt.paged ||
      !receipt.unchanged ||
      receipt.commits.isNotEmpty ||
      known.count != previous.commits.length ||
      !known.matches(receipt.snapshot) ||
      previous.branchScope != receipt.branchScope ||
      !sameMobileGitBranch(previous.selectedBranch, receipt.selectedBranch) ||
      !sameMobileGitTag(previous.selectedTag, receipt.selectedTag) ||
      receipt.truncated != previous.truncated ||
      (oldCursor == null) != (cursor == null) ||
      (cursor != null &&
          (cursor.offset != known.count ||
              cursor.offset != oldCursor!.offset ||
              cursor.fingerprint != oldCursor.fingerprint))) {
    throw StateError('Host did not confirm the cached Git history snapshot.');
  }
  return MobileWorkspaceGitHistory(
    branch: receipt.branch,
    commits: previous.commits,
    branchScope: receipt.branchScope,
    refs: receipt.refs,
    truncated: receipt.truncated,
    paged: true,
    selectedBranch: receipt.selectedBranch,
    selectedTag: receipt.selectedTag,
    nextCursor: cursor,
    snapshot: receipt.snapshot,
    detachedHead: receipt.detachedHead,
    checkoutSupported: receipt.checkoutSupported,
  );
}

class const MobileWorkspaceGitChangedFile({
  required final String relativePath,
  required final String status,
  final String? oldPath,
  final String? newPath,
}) {
  factory fromJson(Map<String, Object?> json) => MobileWorkspaceGitChangedFile(
    relativePath: json.requiredString('relativePath'),
    status: json['status'] as String? ?? 'modified',
    oldPath: json.optionalString('oldPath'),
    newPath: json.optionalString('newPath'),
  );
}

class const MobileWorkspaceGitComparison({
  required final String? baseCommit,
  required final String targetCommit,
  required final List<MobileWorkspaceGitChangedFile> items,
  required final bool truncated,
  final bool includeBranches = false,
  final MobileGitSelectedTag? selectedTag,
}) {
  factory fromJson(Map<String, Object?> json) => MobileWorkspaceGitComparison(
    baseCommit: json.optionalString('baseCommit'),
    targetCommit: json.requiredString('targetCommit'),
    includeBranches: json['includeBranches'] == true,
    selectedTag: json['selectedTag'] == null
        ? null
        : MobileGitSelectedTag.fromJson(asJsonMap(json['selectedTag'])),
    items: <MobileWorkspaceGitChangedFile>[
      for (final item in json['items'] as List<Object?>? ?? const <Object?>[])
        if (item is Map)
          MobileWorkspaceGitChangedFile.fromJson(asJsonMap(item)),
    ],
    truncated: json['truncated'] == true,
  );
}

class const MobileWorkspaceGitRevisionPatch({
  required final String? baseCommit,
  required final String targetCommit,
  required final String relativePath,
  required final String patch,
  required final bool truncated,
  final bool fullContext = false,
  final bool includeBranches = false,
  final MobileGitSelectedTag? selectedTag,
}) {
  factory fromJson(Map<String, Object?> json) =>
      MobileWorkspaceGitRevisionPatch(
        baseCommit: json.optionalString('baseCommit'),
        targetCommit: json.requiredString('targetCommit'),
        relativePath: json.requiredString('relativePath'),
        patch: json['patch'] as String? ?? '',
        truncated: json['truncated'] == true,
        fullContext: json['fullContext'] == true,
        includeBranches: json['includeBranches'] == true,
        selectedTag: json['selectedTag'] == null
            ? null
            : MobileGitSelectedTag.fromJson(asJsonMap(json['selectedTag'])),
      );
}

/// Exact, bounded staged-tree review returned by the authenticated Host.
class const MobileGitCommitPreview({
  required final String workspaceId,
  required final String branch,
  required final String headOid,
  required final String indexTreeOid,
  required final int stagedFiles,
  required final List<String> paths,
}) {
  static bool validOid(String value) =>
      value.length == 40 && !RegExp(r'[^0-9a-f]').hasMatch(value);

  factory fromJson(Map<String, Object?> json) {
    final workspace = json.requiredString('workspaceId');
    final branch = json.requiredString('branch');
    final head = json.requiredString('headOid');
    final tree = json.requiredString('indexTreeOid');
    final count = json['stagedFiles'];
    final raw = json['paths'];
    if (workspace.isEmpty ||
        branch.trim().isEmpty ||
        !validOid(head) ||
        !validOid(tree) ||
        count is! int ||
        count < 0 ||
        raw is! List ||
        raw.length > 200 ||
        raw.length != (count < 200 ? count : 200) ||
        raw.any((path) => path is! String || path.isEmpty)) {
      throw const FormatException('Invalid staged commit preview.');
    }
    return MobileGitCommitPreview(
      workspaceId: workspace,
      branch: branch,
      headOid: head,
      indexTreeOid: tree,
      stagedFiles: count,
      paths: List.unmodifiable(raw.cast<String>()),
    );
  }

  Map<String, Object?> toExpectedJson() => {
    'workspaceId': workspaceId,
    'expectedBranch': branch,
    'expectedHeadOid': headOid,
    'expectedIndexTreeOid': indexTreeOid,
  };

  bool matchesResponse(
    Map<String, Object?> json, {
    String headKey = 'headOid',
  }) =>
      json['workspaceId'] == workspaceId &&
      json['branch'] == branch &&
      json[headKey] == headOid &&
      json['indexTreeOid'] == indexTreeOid;

  bool get hasMorePaths => stagedFiles > paths.length;
}

class const MobileGitStagedPatch({
  required final String relativePath,
  required final String patch,
  required final bool truncated,
}) {
  factory fromJson(Map<String, Object?> json) => MobileGitStagedPatch(
    relativePath: json.requiredString('relativePath'),
    patch: json['patch'] as String,
    truncated: json['truncated'] == true,
  );
}

enum MobileGitSyncAction {
  fetch('fetch'),
  pull('pull'),
  push('push'),
  setUpstream('setUpstream');

  MobileGitSyncAction(this.wireName);
  final String wireName;
}

class const MobileGitSyncTarget({
  required final String remote,
  required final String branch,
}) {
  factory fromJson(Map<String, Object?> json) {
    final remote = json.requiredString('remote');
    final branch = json.requiredString('branch');
    if (remote.isEmpty || branch.isEmpty) {
      throw const FormatException('Invalid Git remote target.');
    }
    return MobileGitSyncTarget(remote: remote, branch: branch);
  }
  String get label => '$remote/$branch';
  bool matches(MobileGitSyncTarget? other) =>
      other?.remote == remote && other?.branch == branch;
}

class const MobileGitSyncState({
  required final String workspaceId,
  required final String? branch,
  required final String? headOid,
  required final MobileGitSyncTarget? upstream,
  required final int? ahead,
  required final int? behind,
  required final bool clean,
  required final bool operationInProgress,
  required final List<String> remotes,
  required final List<MobileGitSyncTarget> remoteBranches,
  required final bool remoteBranchesTruncated,
}) {
  factory fromJson(Map<String, Object?> json) {
    final workspace = json.requiredString('workspaceId');
    final branch = json.optionalString('branch');
    final head = json.optionalString('headOid');
    final rawRemotes = json['remotes'];
    final rawBranches = json['remoteBranches'];
    final ahead = json['ahead'];
    final behind = json['behind'];
    if (workspace.isEmpty ||
        (branch != null && branch.isEmpty) ||
        (head != null && !MobileGitCommitPreview.validOid(head)) ||
        rawRemotes is! List ||
        rawRemotes.any((item) => item is! String || item.isEmpty) ||
        rawBranches is! List ||
        rawBranches.length > 512 ||
        (ahead != null && (ahead is! int || ahead < 0)) ||
        (behind != null && (behind is! int || behind < 0)) ||
        json['clean'] is! bool ||
        json['operationInProgress'] is! bool ||
        json['remoteBranchesTruncated'] is! bool) {
      throw const FormatException('Invalid Git synchronization state.');
    }
    final remotes = List<String>.unmodifiable(rawRemotes.cast<String>());
    final targets = rawBranches
        .map((item) => MobileGitSyncTarget.fromJson(asJsonMap(item)))
        .toList();
    final upstream = json['upstream'] == null
        ? null
        : MobileGitSyncTarget.fromJson(asJsonMap(json['upstream']));
    if (targets.any((target) => !remotes.contains(target.remote)) ||
        (upstream != null && !remotes.contains(upstream.remote))) {
      throw const FormatException('Git target refers to an unknown remote.');
    }
    return MobileGitSyncState(
      workspaceId: workspace,
      branch: branch,
      headOid: head,
      upstream: upstream,
      ahead: ahead as int?,
      behind: behind as int?,
      clean: json['clean'] as bool,
      operationInProgress: json['operationInProgress'] as bool,
      remotes: remotes,
      remoteBranches: List.unmodifiable(targets),
      remoteBranchesTruncated: json['remoteBranchesTruncated'] as bool,
    );
  }

  bool get canSyncBranch =>
      branch != null && headOid != null && !operationInProgress;
  Map<String, Object?> toExpectedJson() => {
    'workspaceId': workspaceId,
    'expectedBranch': branch,
    'expectedHeadOid': headOid,
    'expectedRemote': upstream?.remote,
    'expectedRemoteBranch': upstream?.branch,
  };
}

class const MobileGitStashItem({
  required final String oid,
  required final String message,
}) {
  factory fromJson(Map<String, Object?> json) {
    final oid = json.requiredString('oid');
    if (!MobileGitCommitPreview.validOid(oid)) {
      throw const FormatException('Invalid stash identity.');
    }
    return MobileGitStashItem(
      oid: oid,
      message: json.requiredString('message'),
    );
  }
}

class const MobileGitIgnoreReview({
  required final String workspaceId,
  required final String relativePath,
  required final String pattern,
  required final String token,
}) {
  factory fromJson(Map<String, Object?> json) {
    final token = json.requiredString('token');
    final pattern = json.requiredString('pattern');
    if (!RegExp(r'^[a-f0-9]{64}$').hasMatch(token) ||
        !pattern.startsWith('/') ||
        pattern.contains('\n') ||
        pattern.contains('\r')) {
      throw const FormatException('Invalid Git ignore review.');
    }
    return MobileGitIgnoreReview(
      workspaceId: json.requiredString('workspaceId'),
      relativePath: json.requiredString('relativePath'),
      pattern: pattern,
      token: token,
    );
  }
}

class const MobileGitIgnoreResult({
  required final bool added,
  required final bool ignored,
});

class const MobileGitDiscardReview({
  required final String workspaceId,
  required final String relativePath,
  required final String token,
}) {
  factory fromJson(Map<String, Object?> json) {
    final token = json.requiredString('token');
    if (!RegExp(r'^[0-9a-f]{64}$').hasMatch(token)) {
      throw const FormatException('Invalid discard review token.');
    }
    return MobileGitDiscardReview(
      workspaceId: json.requiredString('workspaceId'),
      relativePath: json.requiredString('relativePath'),
      token: token,
    );
  }
}

class const MobileGitStashPreview({
  required final String workspaceId,
  required final String oid,
  required final String stagedPatch,
  required final String unstagedPatch,
  required final bool stagedTruncated,
  required final bool unstagedTruncated,
}) {
  factory fromJson(Map<String, Object?> json) {
    final workspaceId = json.requiredString('workspaceId');
    final oid = json.requiredString('oid');
    final staged = json['stagedPatch'];
    final unstaged = json['unstagedPatch'];
    if (!MobileGitCommitPreview.validOid(oid) ||
        staged is! String ||
        unstaged is! String ||
        staged.length > 256 * 1024 ||
        unstaged.length > 256 * 1024 ||
        json['stagedTruncated'] is! bool ||
        json['unstagedTruncated'] is! bool) {
      throw const FormatException('Invalid stash preview.');
    }
    return MobileGitStashPreview(
      workspaceId: workspaceId,
      oid: oid,
      stagedPatch: staged,
      unstagedPatch: unstaged,
      stagedTruncated: json['stagedTruncated'] as bool,
      unstagedTruncated: json['unstagedTruncated'] as bool,
    );
  }
}

/// Pop can apply successfully but fail to confirm removal of the stash.
class const MobileGitStashPopResult({
  required final MobileGitStashState state,
  required final bool dropConfirmed,
}) {}

class const MobileGitStashState({
  required final String workspaceId,
  required final String? branch,
  required final String? headOid,
  required final bool trackedChanges,
  required final bool operationInProgress,
  required final List<MobileGitStashItem> items,
  required final bool truncated,
}) {
  factory fromJson(Map<String, Object?> json) {
    final id = json.requiredString('workspaceId');
    final branch = json.optionalString('branch');
    final head = json.optionalString('headOid');
    final raw = json['items'];
    if (id.isEmpty ||
        (head != null && !MobileGitCommitPreview.validOid(head)) ||
        raw is! List ||
        raw.length > 100 ||
        json['trackedChanges'] is! bool ||
        json['operationInProgress'] is! bool ||
        json['truncated'] is! bool) {
      throw const FormatException('Invalid stash state.');
    }
    return MobileGitStashState(
      workspaceId: id,
      branch: branch,
      headOid: head,
      trackedChanges: json['trackedChanges'] as bool,
      operationInProgress: json['operationInProgress'] as bool,
      items: List.unmodifiable(
        raw.map((item) => MobileGitStashItem.fromJson(asJsonMap(item))),
      ),
      truncated: json['truncated'] as bool,
    );
  }
  bool get canMutate =>
      branch != null &&
      branch!.isNotEmpty &&
      headOid != null &&
      !operationInProgress;
  Map<String, Object?> toExpectedJson() => {
    'workspaceId': workspaceId,
    'expectedBranch': branch,
    'expectedHeadOid': headOid,
  };
}

class const MobileWorkspaceGitStatus({
  required final List<MobileWorkspaceGitStatusEntry> items,
  required final bool truncated,
  final bool detachedHead = false,
  final bool checkoutSupported = false,
  final bool recentPreview = false,
}) {
  factory fromJson(Map<String, Object?> json) => MobileWorkspaceGitStatus(
    detachedHead: json['detachedHead'] == true,
    checkoutSupported: json['checkoutSupported'] == true,
    items: List<MobileWorkspaceGitStatusEntry>.unmodifiable([
      for (final item in json['items'] as List<Object?>? ?? const <Object?>[])
        if (item is Map)
          MobileWorkspaceGitStatusEntry.fromJson(asJsonMap(item)),
    ]),
    truncated: json['truncated'] == true,
  );
}

bool mobileWorkspaceFileCanShare(int totalBytes) =>
    totalBytes >= 0 && totalBytes <= maxMobileWorkspaceShareBytes;

class const PromptFileUploadResult({required final String hostPath}) {
  factory fromJson(Map<String, Object?> json) =>
      PromptFileUploadResult(hostPath: json.requiredString('path'));
}
