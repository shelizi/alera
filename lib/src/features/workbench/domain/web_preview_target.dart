/// What a `webPreview` tab shows. The Rust mirror, which the Host checks a tab
/// with before it is stored, is `rust/alera-core/src/web_preview.rs`.
sealed class WebPreviewTarget {
  const WebPreviewTarget();

  static const _maxLength = 8192;
  static const sourcePayloadKey = 'source';
  static const valuePayloadKey = 'value';

  /// Null for a tab nobody may load, such as one an older Host stored without
  /// a check.
  static WebPreviewTarget? fromPayload(Map<String, Object?> payload) {
    final value = payload[valuePayloadKey];
    if (value is! String) return null;
    return switch (payload[sourcePayloadKey]) {
      'file' => file(value),
      'url' => url(value),
      _ => null,
    };
  }

  static WebPreviewFile? file(String value) {
    final path = webPreviewPathParts(value)?.join('/');
    return path != null && isWebPreviewFilePath(path)
        ? WebPreviewFile._(path)
        : null;
  }

  /// Only what a browser opens as a page. A name and password in front of the
  /// host are refused, since they make an address look like another.
  static WebPreviewUrl? url(String value) {
    final text = value.trim();
    if (text.length > _maxLength ||
        text.contains('\\') ||
        RegExp(r'[\s\x00-\x1f\x7f]').hasMatch(text)) {
      return null;
    }
    final uri = Uri.tryParse(text);
    if (uri == null ||
        !(uri.isScheme('http') || uri.isScheme('https')) ||
        !text.contains('://') ||
        uri.host.isEmpty ||
        uri.authority.contains('@')) {
      return null;
    }
    return WebPreviewUrl._(text, uri);
  }

  /// What the user typed as an address, which may lack its scheme. A server on
  /// this computer rarely has a certificate, so it gets http.
  static WebPreviewUrl? typed(String value) {
    final text = value.trim();
    if (text.isEmpty) return null;
    if (text.contains('://')) return url(text);
    final host = Uri.tryParse('http://$text')?.host ?? '';
    final here =
        host == 'localhost' ||
        host.endsWith('.localhost') ||
        host.contains(':') ||
        RegExp(r'^\d+\.\d+\.\d+\.\d+$').hasMatch(host);
    if (!here && !host.contains('.')) return null;
    return url('${here ? 'http' : 'https'}://$text');
  }

  Map<String, Object?> get payload;

  /// The name of its tab.
  String get title;
}

final class WebPreviewFile extends WebPreviewTarget {
  const WebPreviewFile._(this.path);

  /// Relative to the workspace, with `/` between its parts.
  final String path;

  @override
  Map<String, Object?> get payload => {
    WebPreviewTarget.sourcePayloadKey: 'file',
    WebPreviewTarget.valuePayloadKey: path,
  };

  @override
  String get title => path.split('/').last;

  @override
  bool operator ==(Object other) =>
      other is WebPreviewFile && other.path == path;

  @override
  int get hashCode => path.hashCode;
}

final class WebPreviewUrl extends WebPreviewTarget {
  const WebPreviewUrl._(this.value, this.uri);
  final String value;
  final Uri uri;

  @override
  Map<String, Object?> get payload => {
    WebPreviewTarget.sourcePayloadKey: 'url',
    WebPreviewTarget.valuePayloadKey: value,
  };

  @override
  String get title => uri.hasPort ? '${uri.host}:${uri.port}' : uri.host;

  @override
  bool operator ==(Object other) =>
      other is WebPreviewUrl && other.value == value;

  @override
  int get hashCode => value.hashCode;
}

bool isWebPreviewFilePath(String path) {
  final lower = path.toLowerCase();
  return lower.endsWith('.html') || lower.endsWith('.htm');
}

/// The parts of a path inside a workspace, or null when it is not plainly
/// inside. A colon would name a drive or an alternate stream on Windows.
List<String>? webPreviewPathParts(String value) {
  if (value.isEmpty || value.length > WebPreviewTarget._maxLength) return null;
  final path = value.replaceAll('\\', '/');
  if (path.startsWith('/') || RegExp(r'[:\x00-\x1f\x7f]').hasMatch(path)) {
    return null;
  }
  final parts = [
    for (final part in path.split('/'))
      if (part.isNotEmpty && part != '.') part,
  ];
  final leaves = parts.any(
    (part) => part.replaceFirst(RegExp(r'[ .]+$'), '').isEmpty,
  );
  return parts.isEmpty || leaves ? null : parts;
}
