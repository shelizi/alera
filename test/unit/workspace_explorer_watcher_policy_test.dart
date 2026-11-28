import 'package:alera/src/features/workbench/presentation/workspace_explorer.dart';
import 'package:flutter_test/flutter_test.dart';

bool _legacyTouchesSearch(List<String> paths, Set<String> excludedDirectories) {
  final excluded = <String>{
    '.git',
    '.hg',
    '.svn',
    for (final name in excludedDirectories) name.toLowerCase(),
  };
  return paths.isEmpty ||
      paths.any((path) {
        if (path.isEmpty) return true;
        final parts = path
            .split('/')
            .map((part) => part.toLowerCase())
            .toList();
        for (var index = 0; index < parts.length; index++) {
          final part = parts[index];
          if (part == '.git') {
            if (index + 1 == parts.length) return true;
            return const {
              'info',
              'config',
              'config.worktree',
              'worktrees',
            }.contains(parts[index + 1]);
          }
          if (excluded.contains(part)) return false;
        }
        return true;
      });
}

WorkspaceExplorerWatchSearchRefresh _legacyRefresh(
  List<String> paths,
  List<String>? hints,
  Iterable<String> exclusions,
) {
  final excluded = exclusions.toSet();
  final deferred = hints?.toSet() ?? const <String>{};
  final prompt = paths
      .where((path) => path.isEmpty || !deferred.contains(path))
      .toList(growable: false);
  final relevantPrompt =
      paths.isEmpty ||
      (prompt.isNotEmpty && _legacyTouchesSearch(prompt, excluded));
  if (relevantPrompt) {
    return paths.isEmpty || paths.contains('')
        ? WorkspaceExplorerWatchSearchRefresh.full
        : WorkspaceExplorerWatchSearchRefresh.incremental;
  }
  if (paths.any(
    (path) => deferred.contains(path) && _legacyTouchesSearch([path], excluded),
  )) {
    return WorkspaceExplorerWatchSearchRefresh.deferred;
  }
  return WorkspaceExplorerWatchSearchRefresh.none;
}

void main() {
  test('single-pass watcher classification matches legacy routing', () {
    const paths = [
      '',
      'src/main.dart',
      'src/.git',
      '.git/objects/pack/x',
      '.git/CONFIG',
      'src/.GIT/worktrees/x/gitdir',
      '.git/',
      '.git//info',
      '.git/info/ignored',
      'node_modules/pkg/.git/config',
      'DIST/generated.js',
      'a/.HG/cache',
      '.svn/wc.db',
      'my.git-project/main.dart',
      'a//file',
      '/root/file',
      'a/',
      'a/İ/file',
      'a/Σ/file',
    ];
    for (final excluded in <List<String>>[
      [],
      ['NODE_MODULES', 'dist', 'DIST'],
      ['node_modules', '', 'İ', 'Σ'],
    ]) {
      for (final a in paths) {
        expect(
          workspaceExplorerWatcherTouchesSearch(
            changedRelativePaths: [a],
            excludedDirectories: excluded.toSet(),
          ),
          _legacyTouchesSearch([a], excluded.toSet()),
          reason: a,
        );
        for (final b in paths) {
          final changed = [a, b, a];
          for (final hints in <List<String>?>[
            null,
            [],
            [a],
            [b],
            [a, b, a],
            ['unrelated'],
          ]) {
            expect(
              workspaceExplorerWatchSearchRefresh(
                changedRelativePaths: changed,
                deferredQuickOpenPaths: hints,
                excludedDirectories: excluded,
              ),
              _legacyRefresh(changed, hints, excluded),
              reason: 'changed=$changed hints=$hints excluded=$excluded',
            );
          }
        }
      }
      expect(
        workspaceExplorerWatchSearchRefresh(
          changedRelativePaths: [],
          deferredQuickOpenPaths: ['unused'],
          excludedDirectories: excluded,
        ),
        WorkspaceExplorerWatchSearchRefresh.full,
      );
    }
  });

  test(
    'benchmark single-pass watcher batch classification',
    () {
      const exclusions = [
        'node_modules',
        'dist',
        'target',
        'build',
        'vendor',
        'coverage',
        'out',
        'packages',
        'cache',
        '.dart_tool',
      ];
      final ignored = [
        for (var i = 0; i < 1024; i++)
          i.isEven
              ? 'packages/app/node_modules/pkg-$i/lib/generated.js'
              : '.git/objects/pack/$i',
      ];
      final ordinary = [
        for (var i = 0; i < 1024; i++) 'src/feature-$i/main.dart',
      ];
      final small = ignored.take(16).toList();
      final cases = <(String, List<String>, List<String>?)>[
        ('excluded-deferred', ignored, ignored),
        ('excluded-prompt', ignored, null),
        (
          'mixed-deferred',
          [...ignored.take(512), ...ordinary.take(512)],
          ordinary.take(512).toList(),
        ),
        ('prompt-first', [ordinary.first, ...ignored.take(1023)], ignored),
        ('root-last', [...ignored.take(1023), ''], ignored),
        ('small-batch', [...small.take(15), ordinary.first], null),
      ];
      for (final (label, changed, hints) in cases) {
        final expected = _legacyRefresh(changed, hints, exclusions);
        WorkspaceExplorerWatchSearchRefresh runNew() =>
            workspaceExplorerWatchSearchRefresh(
              changedRelativePaths: changed,
              deferredQuickOpenPaths: hints,
              excludedDirectories: exclusions,
            );
        expect(runNew(), expected);
        final iterations = changed.length <= 16 ? 3000 : 100;
        int measure(bool compact) {
          var result = WorkspaceExplorerWatchSearchRefresh.none;
          final watch = Stopwatch()..start();
          for (var i = 0; i < iterations; i++) {
            result = compact
                ? runNew()
                : _legacyRefresh(changed, hints, exclusions);
          }
          watch.stop();
          expect(result, expected);
          return watch.elapsedMicroseconds;
        }

        measure(false);
        measure(true);
        final before = <int>[];
        final after = <int>[];
        for (var i = 0; i < 9; i++) {
          for (final compact in i.isEven ? [false, true] : [true, false]) {
            (compact ? after : before).add(measure(compact));
          }
        }
        before.sort();
        after.sort();
        // ignore: avoid_print
        print(
          'Watcher routing $label paths=${changed.length} '
          'before_us=${before[4] / iterations} '
          'after_us=${after[4] / iterations} '
          'speedup=${before[4] / after[4]}',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );
  test('an empty changed-path batch still refreshes quick-open', () {
    expect(
      workspaceExplorerWatcherTouchesSearch(
        changedRelativePaths: const [],
        excludedDirectories: const {'node_modules'},
      ),
      isTrue,
    );
  });

  test('only excluded metadata directories do not invalidate quick-open', () {
    expect(
      workspaceExplorerWatcherTouchesSearch(
        changedRelativePaths: const [
          '.git/objects/pack/1',
          'src/.HG/store/cache',
          'dist/generated.js',
        ],
        excludedDirectories: const {'dist'},
      ),
      isFalse,
    );
  });

  test(
    'one relevant source change invalidates even when mixed with ignored paths',
    () {
      expect(
        workspaceExplorerWatcherTouchesSearch(
          changedRelativePaths: const [
            '.svn/wc.db',
            'node_modules/pkg/index.js',
            'src/my_widget.dart',
          ],
          excludedDirectories: const {'node_modules'},
        ),
        isTrue,
      );
    },
  );

  test('ignore and worktree metadata changes reconcile the index', () {
    for (final path in [
      '',
      '.git',
      '.git/info',
      '.git/info/exclude',
      '.git/config',
      '.git/config.worktree',
      '.git/worktrees/new-worktree/gitdir',
      'src/.gitignore',
      'src/.ignore',
    ]) {
      expect(
        workspaceExplorerWatcherTouchesSearch(
          changedRelativePaths: [path],
          excludedDirectories: const {'node_modules'},
        ),
        isTrue,
        reason: path,
      );
    }
    expect(
      workspaceExplorerWatcherTouchesSearch(
        changedRelativePaths: const [
          'node_modules/pkg/.git/config',
          '.git/objects/pack/a',
        ],
        excludedDirectories: const {'node_modules'},
      ),
      isFalse,
    );
  });

  test('similarly named real folders are not excluded by substring', () {
    expect(
      workspaceExplorerWatcherTouchesSearch(
        changedRelativePaths: const ['my.git-project/src.dart'],
        excludedDirectories: const {'.git'},
      ),
      isTrue,
    );
  });
}
