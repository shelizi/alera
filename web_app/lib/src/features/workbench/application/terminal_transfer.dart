import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'terminal_transfer.g.dart';

/// A file on the computer that runs the browser.
abstract interface class LocalFile {
  String get name;
  int get size;
  Stream<List<int>> read();
}

/// Brings files and clipboard text from the browser to the terminal on screen.
abstract interface class TerminalTransfer {
  /// Lets the user choose files. They arrive at the current receiver.
  void pick();

  /// Lets the user choose files for something other than a terminal. Never
  /// completes when they choose none in a browser that does not say so.
  Future<List<LocalFile>> choose();

  /// Returns a function that stops receiving. Files go to the receiver that is
  /// current. A paste is only taken while its [acceptsPaste] is true, so other
  /// text fields keep theirs. Without [onText] the browser pastes text itself.
  /// [onHover] tells when files are dragged over the page and when they left.
  void Function() receive({
    required bool Function() isCurrent,
    required bool Function() acceptsPaste,
    void Function(String text)? onText,
    required void Function(List<LocalFile> files) onFiles,
    void Function(bool over)? onHover,
  });
}

/// `main` supplies the browser's, which only compiles for the web.
@Riverpod(keepAlive: true)
TerminalTransfer terminalTransfer(Ref ref) =>
    throw UnimplementedError('Override terminalTransferProvider.');

/// Uploads [files] and returns the text that names them in a prompt.
Future<String> uploadForPrompt(
  MobileCodexWorkspaceClient client,
  List<LocalFile> files,
) async {
  // Checked first, so that one bad file does not leave half of them uploaded.
  for (final file in files) {
    if (file.size == 0) {
      throw LocalizedError('{name} is empty.', {'name': file.name});
    }
    if (file.size > maxPromptFileBytes) {
      throw LocalizedError('{name} is larger than 32 MiB.', {
        'name': file.name,
      });
    }
  }
  final paths = <String>[];
  for (final file in files) {
    final result = await client.uploadPromptFile(
      name: file.name,
      sizeBytes: file.size,
      openRead: file.read,
    );
    paths.add(result.hostPath);
  }
  return paths.map((path) => '${_quoted(path)} ').join();
}

String _quoted(String path) => path.contains(' ') ? '"$path"' : path;
