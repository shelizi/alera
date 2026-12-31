import 'dart:io';

import 'package:alera/src/features/workbench/application/web_preview_files.dart';
import 'package:alera/src/features/workbench/infra/system_web_preview_browser.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

void main() {
  late Directory folder;
  late String workspace;
  late WebPreviewFiles files;

  setUp(() async {
    folder = await Directory.systemTemp.createTemp('alera-web-preview-');
    workspace = p.join(folder.path, 'workspace');
    for (final path in [
      'workspace/site/index.html',
      'workspace/site/app.js',
      'workspace/site/.env',
      'workspace/.git/config',
      'workspace/.preview/index.html',
      'workspace/.preview/style.css',
      'workspace/shared.css',
      'outside/secret.txt',
    ]) {
      final file = File(p.join(folder.path, path));
      await file.create(recursive: true);
      await file.writeAsString(path);
    }
    files = WebPreviewFiles(workspacePath: workspace);
  });
  tearDown(() => folder.delete(recursive: true));

  Future<String?> read(String requested, {String entry = 'site/index.html'}) =>
      files.resolve(entry: entry, requested: requested);

  test('a page reads the files of its workspace', () async {
    for (final path in ['site/index.html', 'site/app.js', 'shared.css']) {
      final file = await read(path);
      expect(file, isNotNull, reason: path);
      expect(await File(file!).readAsString(), 'workspace/$path');
    }
  });

  test('nothing outside, hidden or missing is given', () async {
    for (final path in [
      '',
      'site',
      'site/none.js',
      '../outside/secret.txt',
      'site/../../outside/secret.txt',
      'site/.env',
      '.git/config',
      '.preview/style.css',
      p.join(folder.path, 'outside', 'secret.txt'),
    ]) {
      expect(await read(path), isNull, reason: path);
    }
  });

  test('a page in a hidden folder reads that folder only', () async {
    const entry = '.preview/index.html';
    expect(await read('.preview/style.css', entry: entry), isNotNull);
    expect(await read('.git/config', entry: entry), isNull);
  });

  test('a workspace that comes back later is found', () async {
    final later = p.join(folder.path, 'later');
    final files = WebPreviewFiles(workspacePath: later);
    Future<String?> page() =>
        files.resolve(entry: 'a.html', requested: 'a.html');
    expect(await page(), isNull);
    await File(p.join(later, 'a.html')).create(recursive: true);
    expect(await page(), isNotNull);
  });

  test('a link does not lead out of the workspace', () async {
    try {
      await Link(p.join(workspace, 'site', 'out'))
          .create(p.join(folder.path, 'outside'));
      await Link(p.join(workspace, 'site', 'git'))
          .create(p.join(workspace, '.git'));
    } on FileSystemException {
      markTestSkipped('This account may not make links.');
      return;
    }
    expect(await read('site/out/secret.txt'), isNull);
    expect(await read('site/git/config'), isNull);
  });

  test('a page leads only to the network and its own files', () {
    final own = Uri.parse('https://resource-1.webview.invalid/');
    bool may(String address, {bool mainFrame = true}) =>
        mayWebPreviewOpen(Uri.parse(address), files: own, mainFrame: mainFrame);
    expect(may('http://localhost:3000/'), isTrue);
    expect(may('https://alera.dev/'), isTrue);
    expect(
      mayWebPreviewOpen(
        Uri.parse('webview-all-resource://a/index.html'),
        files: Uri.parse('webview-all-resource://a/'),
      ),
      isTrue,
    );
    for (final address in [
      'file:///etc/passwd',
      'mailto:a@b.test',
      'ms-settings:',
      'javascript:alert(1)',
      'webview-all-resource://b/index.html',
    ]) {
      expect(may(address), isFalse, reason: address);
      expect(may(address, mainFrame: false), isFalse, reason: address);
    }
    expect(may('data:text/html,x'), isFalse);
    expect(may('data:text/html,x', mainFrame: false), isTrue);
    expect(may('about:srcdoc', mainFrame: false), isTrue);
  });
}
