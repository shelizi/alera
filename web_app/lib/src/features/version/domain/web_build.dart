final _commit = RegExp(r'^[0-9a-f]{7,64}$');

/// Which build of the web app this is. What the build was not told is null,
/// so that nothing is ever shown that is only a guess.
class const WebBuild({
  final String? version,
  final String? commit,

  /// In UTC.
  final DateTime? builtAt,
}) {
  /// The page that is open, as `readme.md` tells to build it.
  static final current = WebBuild.fromParameters(
    version: const String.fromEnvironment('ALERA_WEB_VERSION'),
    commit: const String.fromEnvironment('ALERA_WEB_COMMIT'),
    builtAt: const String.fromEnvironment('ALERA_WEB_BUILD_TIME'),
  );

  factory fromParameters({
    String version = '',
    String commit = '',
    String builtAt = '',
  }) {
    final cleanVersion = version.trim();
    final cleanCommit = commit.trim().toLowerCase();
    return WebBuild(
      version: cleanVersion.isEmpty ? null : cleanVersion,
      commit: _commit.hasMatch(cleanCommit) ? cleanCommit : null,
      builtAt: _utcTime(builtAt),
    );
  }

  String? get shortCommit => commit?.substring(0, 7);

  /// Whether the server has this same build. Null when one of the two does not
  /// say when it was built.
  bool? isSameAs(DateTime? servedBuiltAt) {
    final builtAt = this.builtAt;
    return builtAt == null || servedBuiltAt == null
        ? null
        : builtAt.isAtSameMomentAs(servedBuiltAt);
  }
}

/// When the build on the server was made, from the `version.json` that Flutter
/// writes beside it. The build number is the build time, see `readme.md`.
DateTime? servedBuildTime(Object? versionFile) => switch (versionFile) {
  {'build_number': final String number} => _utcTime(number),
  _ => null,
};

// A time without a zone would be read as the user's own and shown wrong.
DateTime? _utcTime(String text) {
  final time = DateTime.tryParse(text.trim());
  return time != null && time.isUtc ? time : null;
}
