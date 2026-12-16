import 'dart:convert';
import 'dart:math';

import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename.dart';
import 'package:crypto/crypto.dart';

const mobileWorkspaceLanguageNavigationCapability =
    'mobileWorkspaceLanguageNavigationV1';
const maxMobileLanguageDocumentBytes = 256 * 1024;
const maxMobileLanguageLocations = 200;
const maxMobileLanguagePathBytes = 128 * 1024;

enum MobileLanguageNavigationKind {
  definition('Go to definition'),
  references('Find references'),
  implementation('Go to implementation');

  MobileLanguageNavigationKind(this.label);
  final String label;
}

// Match the canonical IDs in alera-core/language_navigation/providers.rs.
// A language extension is only a UI hint; Host status controls availability.
String? mobileNavigationLanguage(String path) {
  final name = path.split('/').last;
  final dot = name.lastIndexOf('.');
  if (dot <= 0) return null;
  return switch (name.substring(dot + 1).toLowerCase()) {
    'rs' => 'rust',
    'go' => 'go',
    'dart' => 'dart',
    'cs' || 'csx' => 'csharp',
    'ts' || 'tsx' || 'mts' || 'cts' => 'typescript',
    'js' || 'jsx' || 'mjs' || 'cjs' => 'javascript',
    'py' || 'pyw' || 'pyi' => 'python',
    'php' || 'phtml' => 'php',
    _ => null,
  };
}

String mobileNavigationDigest(String text) =>
    sha256.convert(utf8.encode(text)).toString();

bool _digest(Object? value) =>
    value is String && RegExp(r'^[0-9a-f]{64}$').hasMatch(value);

bool _workspaceId(Object? value) =>
    value is String &&
    value.isNotEmpty &&
    utf8.encode(value).length <= 256 &&
    !value.runes.any((rune) => rune < 32 || (rune >= 127 && rune <= 159));

bool mobileNavigationToken(Object? value) =>
    value is String &&
    RegExp(r'^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$')
        .hasMatch(value);

String newMobileNavigationToken() {
  final random = Random.secure();
  final bytes = List.generate(16, (_) => random.nextInt(256));
  bytes[6] = (bytes[6] & 15) | 64;
  bytes[8] = (bytes[8] & 63) | 128;
  final hex = bytes
      .map((byte) => byte.toRadixString(16).padLeft(2, '0'))
      .join();
  return '${hex.substring(0, 8)}-${hex.substring(8, 12)}-'
      '${hex.substring(12, 16)}-${hex.substring(16, 20)}-${hex.substring(20)}';
}

bool mobileNavigationPath(Object? value) =>
    value is String &&
    value.isNotEmpty &&
    utf8.encode(value).length <= 4096 &&
    !value.contains('\uFFFD') &&
    value.split('/').every(isSafeMobileWorkspaceFileName);

bool _high(int unit) => unit >= 0xd800 && unit <= 0xdbff;
bool _low(int unit) => unit >= 0xdc00 && unit <= 0xdfff;

/// Reject a split surrogate or a caret inside a CRLF line ending.
bool mobileNavigationCaret(String text, int offset) {
  if (offset < 0 || offset > text.length) return false;
  if (offset == 0 || offset == text.length) return true;
  final previous = text.codeUnitAt(offset - 1);
  final current = text.codeUnitAt(offset);
  return !(_high(previous) && _low(current)) &&
      !(previous == 13 && current == 10);
}

bool _validUtf16(String text) {
  for (var i = 0; i < text.length; i++) {
    final unit = text.codeUnitAt(i);
    if (_high(unit)) {
      if (++i == text.length || !_low(text.codeUnitAt(i))) return false;
    } else if (_low(unit)) {
      return false;
    }
  }
  return true;
}

/// The server uses zero-based logical lines and UTF-16 columns, not wrapped
/// rows or Unicode scalar columns. Never clamp an invalid location.
int? mobileNavigationOffset(String text, int line, int character) {
  if (line < 0 || character < 0) return null;
  var start = 0;
  var current = 0;
  var end = 0;
  while (true) {
    end = start;
    while (end < text.length &&
        text.codeUnitAt(end) != 13 &&
        text.codeUnitAt(end) != 10) {
      end++;
    }
    if (current == line) break;
    if (end == text.length) return null;
    start = end + 1;
    if (text.codeUnitAt(end) == 13 &&
        start < text.length &&
        text.codeUnitAt(start) == 10) {
      start++;
    }
    current++;
  }
  final offset = start + character;
  return offset <= end && mobileNavigationCaret(text, offset) ? offset : null;
}

class MobileLanguageNavigationQuery {
  const MobileLanguageNavigationQuery({
    required this.workspaceId,
    required this.requestToken,
    required this.relativePath,
    required this.expectedSha256,
    required this.text,
    required this.caretUtf16,
    required this.kind,
  });

  final String workspaceId;
  final String requestToken;
  final String relativePath;
  final String expectedSha256;
  final String text;
  final int caretUtf16;
  final MobileLanguageNavigationKind kind;

  String get sourceSha256 => mobileNavigationDigest(text);

  void validate() {
    if (!_workspaceId(workspaceId) ||
        !mobileNavigationToken(requestToken) ||
        !mobileNavigationPath(relativePath) ||
        mobileNavigationLanguage(relativePath) == null ||
        !_digest(expectedSha256) ||
        text.contains('\u0000') ||
        text.length > maxMobileLanguageDocumentBytes ||
        !_validUtf16(text) ||
        utf8.encode(text).length > maxMobileLanguageDocumentBytes ||
        !mobileNavigationCaret(text, caretUtf16)) {
      throw const FormatException('Invalid language navigation source.');
    }
  }

  Map<String, Object?> toPayload() {
    validate();
    return {
      'workspaceId': workspaceId,
      'requestToken': requestToken,
      'query': {
        'relativePath': relativePath,
        'expectedSha256': expectedSha256,
        'text': text,
        'caretUtf16': caretUtf16,
        'kind': kind.name,
      },
    };
  }
}

Set<String> parseMobileLanguageStatus(
  Map<String, Object?> raw,
  String workspaceId,
) {
  final languages = raw['enabledLanguages'];
  if (!_workspaceId(workspaceId) ||
      raw['workspaceId'] != workspaceId ||
      languages is! List ||
      languages.length > 64) {
    throw const FormatException('Invalid language navigation status.');
  }
  final result = <String>{};
  for (final item in languages) {
    if (item is! String ||
        !RegExp(r'^[a-z][a-z0-9-]{0,63}$').hasMatch(item) ||
        !result.add(item)) {
      throw const FormatException('Invalid enabled language.');
    }
  }
  return Set.unmodifiable(result);
}

class MobileLanguageLocation {
  const MobileLanguageLocation({
    required this.relativePath,
    required this.line,
    required this.character,
    required this.sha256,
  });

  final String relativePath;
  final int line;
  final int character;
  final String sha256;

  /// Call only on the exact current draft or a complete verified disk read.
  int? offsetIn(String text) => mobileNavigationDigest(text) == sha256
      ? mobileNavigationOffset(text, line, character)
      : null;
}

class MobileLanguageNavigationResult {
  const MobileLanguageNavigationResult._(
    this.locations,
    this.rejected,
    this.truncated,
  );

  final List<MobileLanguageLocation> locations;
  final int rejected;
  final bool truncated;
  bool get incomplete => rejected > 0 || truncated;

  factory MobileLanguageNavigationResult.parse(
    Map<String, Object?> raw,
    MobileLanguageNavigationQuery query,
  ) {
    final locations = raw['locations'];
    final rejected = raw['rejected'];
    final truncated = raw['truncated'];
    final sourceDigest = query.sourceSha256;
    if (raw['workspaceId'] != query.workspaceId ||
        raw['requestToken'] != query.requestToken ||
        raw['sourceSha256'] != sourceDigest ||
        locations is! List ||
        locations.length > maxMobileLanguageLocations ||
        rejected is! int ||
        rejected < 0 ||
        rejected > 0x7fffffff ||
        truncated is! bool) {
      throw const FormatException('Language navigation response differs.');
    }
    var pathBytes = 0;
    final result = <MobileLanguageLocation>[];
    for (final location in locations) {
      if (location is! Map) {
        throw const FormatException('Invalid language navigation location.');
      }
      final path = location['relativePath'];
      final line = location['line'];
      final character = location['character'];
      final digest = location['sha256'];
      if (!mobileNavigationPath(path) ||
          line is! int ||
          line < 0 ||
          line > maxMobileLanguageDocumentBytes ||
          character is! int ||
          character < 0 ||
          character > maxMobileLanguageDocumentBytes ||
          !_digest(digest)) {
        throw const FormatException('Invalid language navigation location.');
      }
      pathBytes += utf8.encode(path as String).length;
      if (pathBytes > maxMobileLanguagePathBytes) {
        throw const FormatException(
          'Language navigation path budget exceeded.',
        );
      }
      final item = MobileLanguageLocation(
        relativePath: path,
        line: line,
        character: character,
        sha256: digest as String,
      );
      if (path == query.relativePath &&
          (item.sha256 != sourceDigest ||
              mobileNavigationOffset(query.text, line, character) == null)) {
        throw const FormatException(
          'Invalid source-draft navigation location.',
        );
      }
      result.add(item);
    }
    return MobileLanguageNavigationResult._(
      List.unmodifiable(result),
      rejected,
      truncated,
    );
  }
}

abstract interface class MobileLanguageNavigationClient {
  bool get supportsLanguageNavigation;
  Future<Set<String>> loadLanguageNavigationStatus(String workspaceId);
  Future<MobileLanguageNavigationResult> navigateWorkspaceLanguage(
    MobileLanguageNavigationQuery query,
  );
  Future<bool> cancelWorkspaceLanguage(String requestToken);
}
