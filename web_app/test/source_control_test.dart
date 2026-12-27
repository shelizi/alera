import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/domain/path_tree.dart';
import 'package:alera_web/src/features/workbench/domain/source_control.dart';
import 'package:flutter_test/flutter_test.dart';

ChangeRow _change(String path, MobileGitDiffArea area) => (
  .fromJson({
    'relativePath': path,
    'status': 'modified',
    'staged': area == .staged,
    'unstaged': area != .staged,
    'untracked': area == .untracked,
  }),
  area,
);

MobileGitSyncState _sync({
  bool published = true,
  int ahead = 0,
  int behind = 0,
  bool clean = true,
}) => .new(
  workspaceId: 'workspace',
  branch: 'topic',
  headOid: 'a' * 40,
  upstream: published ? .new(remote: 'origin', branch: 'topic') : null,
  ahead: ahead,
  behind: behind,
  clean: clean,
  operationInProgress: false,
  remotes: const ['origin'],
  remoteBranches: const [],
  remoteBranchesTruncated: false,
);

String _line(ChangeLine line) => switch (line) {
  ChangeGroupLine(:final area, :final count) => '${area?.name} $count',
  ChangeFolderLine(:final row) => '${'  ' * row.depth}${row.name}/',
  ChangeFileLine(:final change, :final depth) =>
    '${'  ' * (depth ?? 0)}${change.$1.relativePath}',
};

void main() {
  test('the button offers the next step', () {
    SourceControlAction next(
      MobileGitSyncState? sync, [
      List<ChangeRow> changes = const [],
    ]) => SourceControlState(changes: changes, sync: sync).primary;

    expect(next(null), SourceControlAction.commit);
    expect(next(_sync()), SourceControlAction.fetch);
    expect(next(_sync(published: false)), SourceControlAction.publish);
    expect(next(_sync(ahead: 1)), SourceControlAction.push);
    expect(next(_sync(behind: 1)), SourceControlAction.pull);
    expect(next(_sync(ahead: 1, behind: 1)), SourceControlAction.sync);
    expect(
      next(_sync(behind: 1, clean: false), [_change('a', .unstaged)]),
      SourceControlAction.stageAll,
    );
    expect(
      next(_sync(ahead: 1), [_change('a', .staged)]),
      SourceControlAction.commit,
    );
  });

  test('untracked files are staged with the others but never discarded', () {
    final state = SourceControlState(
      changes: [
        _change('a', .staged),
        _change('a', .unstaged),
        _change('b', .untracked),
      ],
      sync: null,
    );
    expect(state.staged, ['a']);
    expect(state.stageable, ['a', 'b']);
    expect(state.discardable, ['a']);
  });

  test('changes are grouped, filtered and folded', () {
    final changes = [
      _change('lib/src/b.dart', .staged),
      _change('lib/src/a.dart', .unstaged),
      _change('lib/src/deep/c.dart', .unstaged),
      _change('readme.md', .untracked),
    ];
    List<String> lines({
      bool byArea = true,
      bool asTree = true,
      Set<String> collapsed = const {},
      String filter = '',
    }) => changeLines(
      changes,
      byArea: byArea,
      asTree: asTree,
      collapsed: collapsed,
      filter: filter,
    ).map(_line).toList();

    expect(lines(), [
      'staged 1',
      'lib/src/',
      '  lib/src/b.dart',
      'unstaged 2',
      'lib/src/',
      '  deep/',
      '    lib/src/deep/c.dart',
      '  lib/src/a.dart',
      'untracked 1',
      'readme.md',
    ]);
    expect(lines(collapsed: {'group:staged', 'folder:unstaged:lib/src'}), [
      'staged 1',
      'unstaged 2',
      'lib/src/',
      'untracked 1',
      'readme.md',
    ]);
    expect(lines(byArea: false, asTree: false, filter: 'README'), [
      'null 1',
      'readme.md',
    ]);
  });

  test('branches are listed below their folders', () {
    expect(
      [
        for (final row in pathTree([
          for (final name in ['main', 'feat/a', 'feat', 'fix/x/y'])
            (name, name),
        ]))
          '${'  ' * row.depth}${row.name}${row.value == null ? '/' : ''}',
      ],
      ['feat', '  a', 'fix/', '  x/', '    y', 'main'],
    );
  });
}
