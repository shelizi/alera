/// Pure parser and resolver for Git merge conflict markers in a single UTF-8
/// text file. Supports both standard two-way (`<<<<<<<` / `=======` /
/// `>>>>>>>`) and diff3/zdiff3 (`|||||||`) conflict blocks while preserving
/// the input file's dominant line ending.
enum MergeHunkChoice { current, incoming, bothCurrentFirst, bothIncomingFirst, base }

sealed class const GitMergeSegment();

final class const GitMergeTextSegment(final String text) extends GitMergeSegment;

final class const GitMergeConflictHunk({
  required final int index,
  required final String oursLabel,
  required final String ours,
  final String? baseLabel,
  final String? base,
  required final String theirsLabel,
  required final String theirs,
  final MergeHunkChoice? choice,
}) extends GitMergeSegment {
  GitMergeConflictHunk copyWith({
    MergeHunkChoice? choice,
    bool clearChoice = false,
  }) => GitMergeConflictHunk(
    index: index,
    oursLabel: oursLabel,
    ours: ours,
    baseLabel: baseLabel,
    base: base,
    theirsLabel: theirsLabel,
    theirs: theirs,
    choice: clearChoice ? null : (choice ?? this.choice),
  );

  String? get resolvedText {
    return switch (choice) {
      null => null,
      MergeHunkChoice.current => ours,
      MergeHunkChoice.incoming => theirs,
      MergeHunkChoice.bothCurrentFirst => _joinSides(ours, theirs, _dominantLineEnding(ours + theirs)),
      MergeHunkChoice.bothIncomingFirst => _joinSides(theirs, ours, _dominantLineEnding(ours + theirs)),
      MergeHunkChoice.base => base ?? '',
    };
  }
}

final class const GitMergeConflictDocument({
  required final List<GitMergeSegment> segments,
  required final String originalText,
  required final bool hasUnparseableMarkers,
}) {
  List<GitMergeConflictHunk> get hunks => segments
      .whereType<GitMergeConflictHunk>()
      .toList(growable: false);

  int get hunkCount => hunks.length;

  int get resolvedCount => hunks.where((hunk) => hunk.choice != null).length;

  bool get hasHunks => hunks.isNotEmpty;

  bool get allResolved =>
      !hasUnparseableMarkers && hunks.every((hunk) => hunk.choice != null);

  GitMergeConflictDocument resolveHunk(int index, MergeHunkChoice? choice) {
    return GitMergeConflictDocument(
      originalText: originalText,
      hasUnparseableMarkers: hasUnparseableMarkers,
      segments: List<GitMergeSegment>.unmodifiableOf(
        segments.map((segment) {
          if (segment is GitMergeConflictHunk && segment.index == index) {
            return segment.copyWith(choice: choice, clearChoice: choice == null);
          }
          return segment;
        }),
      ),
    );
  }

  GitMergeConflictDocument resolveAll(MergeHunkChoice choice) {
    return GitMergeConflictDocument(
      originalText: originalText,
      hasUnparseableMarkers: hasUnparseableMarkers,
      segments: List<GitMergeSegment>.unmodifiableOf(
        segments.map((segment) {
          if (segment is GitMergeConflictHunk) {
            if (choice == MergeHunkChoice.base && segment.base == null) {
              return segment;
            }
            return segment.copyWith(choice: choice);
          }
          return segment;
        }),
      ),
    );
  }

  /// Returns the merged file text once every conflict hunk has a choice, or
  /// null if any hunk remains unresolved or markers were malformed.
  String? buildMergedText() {
    if (!allResolved) {
      return null;
    }
    final buffer = StringBuffer();
    for (final segment in segments) {
      switch (segment) {
        case GitMergeTextSegment(:final text):
          buffer.write(text);
        case GitMergeConflictHunk(:final resolvedText):
          buffer.write(resolvedText!);
      }
    }
    return buffer.toString();
  }

  /// Builds a draft string keeping unresolved hunks in Git marker form so the
  /// user can transition cleanly into manual editing without losing choices.
  String buildDraftText() {
    final eol = _dominantLineEnding(originalText);
    final buffer = StringBuffer();
    for (final segment in segments) {
      switch (segment) {
        case GitMergeTextSegment(:final text):
          buffer.write(text);
        case GitMergeConflictHunk hunk:
          final resolved = hunk.resolvedText;
          if (resolved != null) {
            buffer.write(resolved);
          } else {
            final oursHeader = hunk.oursLabel.isEmpty
                ? '<<<<<<<'
                : '<<<<<<< ${hunk.oursLabel}';
            final theirsFooter = hunk.theirsLabel.isEmpty
                ? '>>>>>>>'
                : '>>>>>>> ${hunk.theirsLabel}';
            buffer
              ..write(oursHeader)
              ..write(eol)
              ..write(hunk.ours);
            if (hunk.base != null) {
              final baseHeader = (hunk.baseLabel?.isEmpty ?? true)
                  ? '|||||||'
                  : '||||||| ${hunk.baseLabel}';
              buffer
                ..write(baseHeader)
                ..write(eol)
                ..write(hunk.base);
            }
            buffer
              ..write('=======')
              ..write(eol)
              ..write(hunk.theirs)
              ..write(theirsFooter)
              ..write(eol);
          }
      }
    }
    return buffer.toString();
  }
}

final RegExp _conflictMarkerPattern = RegExp(
  r'^(<{7}|\|{7}|={7}|>{7})(?: |$)',
  multiLine: true,
);

bool hasGitConflictMarkers(String text) =>
    _conflictMarkerPattern.hasMatch(text);

GitMergeConflictDocument parseGitMergeConflictDocument(String text) {
  final lines = _splitLinesPreservingEndings(text);
  final segments = <GitMergeSegment>[];
  final plain = StringBuffer();
  var hunkIndex = 0;
  var index = 0;

  void flushPlain() {
    if (plain.isNotEmpty) {
      segments.add(GitMergeTextSegment(plain.toString()));
      plain.clear();
    }
  }

  while (index < lines.length) {
    final line = lines[index];
    final oursMatch = _matchMarker(line, '<<<<<<<');
    if (oursMatch == null) {
      if (_isAnyOtherMarker(line)) {
        return GitMergeConflictDocument(
          segments: List<GitMergeSegment>.unmodifiableOf(<GitMergeSegment>[
            GitMergeTextSegment(text),
          ]),
          originalText: text,
          hasUnparseableMarkers: true,
        );
      }
      plain.write(line);
      index += 1;
      continue;
    }

    final oursBuffer = StringBuffer();
    String? baseLabel;
    StringBuffer? baseBuffer;
    final theirsBuffer = StringBuffer();
    var section = _ConflictSection.ours;
    String? theirsLabel;
    var scan = index + 1;
    var closed = false;

    while (scan < lines.length) {
      final candidate = lines[scan];
      if (_matchMarker(candidate, '<<<<<<<') != null) {
        return GitMergeConflictDocument(
          segments: List<GitMergeSegment>.unmodifiableOf(<GitMergeSegment>[
            GitMergeTextSegment(text),
          ]),
          originalText: text,
          hasUnparseableMarkers: true,
        );
      }
      final baseMatch = _matchMarker(candidate, '|||||||');
      if (baseMatch != null) {
        if (section != _ConflictSection.ours) {
          return GitMergeConflictDocument(
            segments: List<GitMergeSegment>.unmodifiableOf(<GitMergeSegment>[
              GitMergeTextSegment(text),
            ]),
            originalText: text,
            hasUnparseableMarkers: true,
          );
        }
        baseLabel = baseMatch;
        baseBuffer = StringBuffer();
        section = _ConflictSection.base;
        scan += 1;
        continue;
      }
      if (_isEqualsMarker(candidate)) {
        if (section == _ConflictSection.theirs) {
          return GitMergeConflictDocument(
            segments: List<GitMergeSegment>.unmodifiableOf(<GitMergeSegment>[
              GitMergeTextSegment(text),
            ]),
            originalText: text,
            hasUnparseableMarkers: true,
          );
        }
        section = _ConflictSection.theirs;
        scan += 1;
        continue;
      }
      final theirsMatch = _matchMarker(candidate, '>>>>>>>');
      if (theirsMatch != null) {
        if (section != _ConflictSection.theirs) {
          return GitMergeConflictDocument(
            segments: List<GitMergeSegment>.unmodifiableOf(<GitMergeSegment>[
              GitMergeTextSegment(text),
            ]),
            originalText: text,
            hasUnparseableMarkers: true,
          );
        }
        theirsLabel = theirsMatch;
        closed = true;
        scan += 1;
        break;
      }

      switch (section) {
        case _ConflictSection.ours:
          oursBuffer.write(candidate);
        case _ConflictSection.base:
          baseBuffer!.write(candidate);
        case _ConflictSection.theirs:
          theirsBuffer.write(candidate);
      }
      scan += 1;
    }

    if (!closed) {
      return GitMergeConflictDocument(
        segments: List<GitMergeSegment>.unmodifiableOf(<GitMergeSegment>[
          GitMergeTextSegment(text),
        ]),
        originalText: text,
        hasUnparseableMarkers: true,
      );
    }

    flushPlain();
    segments.add(
      GitMergeConflictHunk(
        index: hunkIndex,
        oursLabel: oursMatch,
        ours: oursBuffer.toString(),
        baseLabel: baseLabel,
        base: baseBuffer?.toString(),
        theirsLabel: theirsLabel ?? '',
        theirs: theirsBuffer.toString(),
      ),
    );
    hunkIndex += 1;
    index = scan;
  }

  flushPlain();
  return GitMergeConflictDocument(
    segments: List<GitMergeSegment>.unmodifiableOf(segments),
    originalText: text,
    hasUnparseableMarkers: false,
  );
}

enum _ConflictSection { ours, base, theirs }

List<String> _splitLinesPreservingEndings(String text) {
  if (text.isEmpty) {
    return const <String>[];
  }
  final lines = <String>[];
  var start = 0;
  for (var i = 0; i < text.length; i += 1) {
    if (text.codeUnitAt(i) == 0x0A) {
      lines.add(text.substring(start, i + 1));
      start = i + 1;
    }
  }
  if (start < text.length) {
    lines.add(text.substring(start));
  }
  return lines;
}

String _stripLineEnding(String line) {
  if (line.endsWith('\r\n')) {
    return line.substring(0, line.length - 2);
  }
  if (line.endsWith('\n')) {
    return line.substring(0, line.length - 1);
  }
  return line;
}

String? _matchMarker(String line, String marker) {
  final stripped = _stripLineEnding(line);
  if (stripped == marker) {
    return '';
  }
  if (stripped.startsWith('$marker ')) {
    return stripped.substring(marker.length + 1).trim();
  }
  return null;
}

bool _isEqualsMarker(String line) => _stripLineEnding(line) == '=======';

bool _isAnyOtherMarker(String line) {
  return _matchMarker(line, '|||||||') != null ||
      _isEqualsMarker(line) ||
      _matchMarker(line, '>>>>>>>') != null;
}

String _dominantLineEnding(String text) => text.contains('\r\n') ? '\r\n' : '\n';

String _joinSides(String first, String second, String eol) {
  if (first.isEmpty) {
    return second;
  }
  if (second.isEmpty) {
    return first;
  }
  if (first.endsWith('\n')) {
    return '$first$second';
  }
  return '$first$eol$second';
}
