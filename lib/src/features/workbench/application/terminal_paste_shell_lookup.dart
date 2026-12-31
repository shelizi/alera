import 'package:alera/src/features/workbench/domain/terminal_path_paste.dart';

/// The quoting for a path dropped on [sessionId], from an
/// `orchestration.terminals` reply. Null keeps the format without a shell: an
/// Agent reads the terminal, or the Host does not know the shell.
TerminalPasteShell? decodeTerminalPasteShell(Object? reply, String sessionId) {
  if (reply is! Map || reply['items'] is! List) return null;
  for (final item in (reply['items'] as List).whereType<Map>()) {
    if (item['handle'] != sessionId) continue;
    if (item['running'] != true ||
        item['agentType'] != null ||
        item['displayAgentType'] != null) {
      return null;
    }
    return switch (item['shellFamily']) {
      'cmd' => .cmd,
      'powershell' => .powerShell,
      'posix' => .posix,
      _ => null,
    };
  }
  return null;
}
