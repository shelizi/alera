import 'package:alera/src/app/providers.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_chat_files.dart';
import 'package:alera/src/features/workbench/infra/terminal_clipboard.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:file_selector/file_selector.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// What this desktop offers to a chat.
ManagementChatPlatform managementDesktopChatPlatform(
  WidgetRef ref,
  ManagementAgentClient client, {
  void Function(String sessionId, String title)? openChat,
}) => ManagementChatPlatform(
  pickFiles: () async => [
    for (final file in await openFiles()) ManagementAttachment.file(file.path),
  ],
  pastedFiles: () => managementPastedFiles(const NativeTerminalClipboard()),
  findFiles: (sessionId, query) => findManagementChatFiles(
    client: client,
    workbench: ref.read(workbenchControllerProvider),
    files: ref.read(workspaceFileServiceProvider),
    excludedDirectories: ref
        .read(settingsControllerProvider)
        .editor
        .quickOpenExcludedDirectories,
    sessionId: sessionId,
    query: query,
  ),
  openChat: openChat,
);
