import 'dart:convert';

import 'management_session_cache.dart';

/// A file that some words of a message may mean.
class ManagementLinkedFile {
  const ManagementLinkedFile({
    required this.file,
    required this.shown,
    this.project,
    this.worktree,
    this.workspaceId,
  });
  final ManagementAttachment file;

  /// Its path below the worktree, or the whole one outside of all.
  final String shown;
  final String? project;
  final String? worktree;

  /// The workspace of that worktree, where the Host has one for it.
  final String? workspaceId;
}

/// The name of a file in the words of a message, and where the Host found it.
class ManagementFileLink {
  const ManagementFileLink._({
    required this.text,
    required this.files,
    required this.near,
    required this.more,
    required this.line,
    required String source,
  }) : _source = source;

  static List<ManagementFileLink> listFrom(Object? value, {String? messageId}) {
    final found = <ManagementFileLink>[];
    for (final item in managementItems(value)) {
      final text = item['text'];
      if (text is! String || text.isEmpty) continue;
      final files = [
        for (final each in managementItems(item['files']))
          for (final file in ManagementAttachment.listFrom([
            each,
          ], messageId: messageId))
            ManagementLinkedFile(
              file: file,
              shown: each['shown'] as String? ?? file.name,
              project: each['project'] as String?,
              worktree: each['worktree'] as String?,
              workspaceId: each['workspaceId'] as String?,
            ),
      ];
      if (files.isEmpty) continue;
      found.add(
        ManagementFileLink._(
          text: text,
          files: files,
          near: item['near'] == true,
          more: item['more'] == true,
          line: item['line'] as int?,
          source: jsonEncode(item),
        ),
      );
    }
    // The longest first, because one name may be the end of another.
    return found..sort((a, b) => b.text.length.compareTo(a.text.length));
  }

  /// As it stands in the message, with the line.
  final String text;
  final List<ManagementLinkedFile> files;

  /// Whether it lies where the Agent works. Any other place is only offered.
  final bool near;

  /// Whether there are more than [files].
  final bool more;
  final int? line;
  final String _source;

  /// The only file it can mean, or null when somebody has to choose.
  ManagementLinkedFile? get only =>
      near && files.length == 1 && !more ? files.single : null;

  @override
  bool operator ==(Object other) =>
      other is ManagementFileLink && other._source == _source;

  @override
  int get hashCode => _source.hashCode;

  /// [words] in pieces, each with the link it is, if any.
  static List<(String, ManagementFileLink?)> split(
    String words,
    List<ManagementFileLink> links,
  ) {
    final pieces = <(String, ManagementFileLink?)>[];
    var plain = 0;
    var at = 0;
    while (at < words.length && links.isNotEmpty) {
      ManagementFileLink? next;
      var place = words.length;
      for (final link in links) {
        final found = _find(words, link.text, at);
        if (found >= 0 && found < place) (next, place) = (link, found);
      }
      if (next == null) break;
      if (place > plain) pieces.add((words.substring(plain, place), null));
      pieces.add((next.text, next));
      plain = at = place + next.text.length;
    }
    if (plain < words.length) pieces.add((words.substring(plain), null));
    return pieces;
  }

  static final _before = RegExp(r'[A-Za-z0-9_\-./\\]');
  static final _after = RegExp(r'[A-Za-z0-9_\-]');

  /// Only as a whole name, though other scripts may touch it.
  static int _find(String words, String name, int from) {
    var at = words.indexOf(name, from);
    while (at >= 0) {
      final end = at + name.length;
      if ((at == 0 || !_before.hasMatch(words[at - 1])) &&
          (end == words.length || !_after.hasMatch(words[end]))) {
        return at;
      }
      at = words.indexOf(name, at + 1);
    }
    return -1;
  }
}
