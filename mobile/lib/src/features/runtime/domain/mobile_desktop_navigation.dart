import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_workspace_entry_details.dart';

const mobileDesktopNavigationCapability = 'mobileDesktopNavigationV1';

bool canNavigateDesktopFile(MobileWorkspaceDirectoryEntry entry) =>
    !entry.isDirectory &&
    canInspectWorkspaceEntryDetails(entry) &&
    utf8.encode(entry.relativePath).length <= 1024;

bool validDesktopNavigationId(Object? value) =>
    value is String &&
    value.isNotEmpty &&
    utf8.encode(value).length <= 128 &&
    !value.runes.any((rune) => rune < 32 || (rune >= 127 && rune <= 159));

bool validDesktopNavigationRequestId(Object? value) =>
    value is String &&
    RegExp(r'^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$')
        .hasMatch(value);

enum DesktopNavigationAction {
  open('open_file', 'Open in desktop editor'),
  reveal('reveal_file', 'Reveal in desktop Explorer');

  DesktopNavigationAction(this.wire, this.label);
  final String wire;
  final String label;
}

class DesktopNavigationTarget {
  const DesktopNavigationTarget({
    required this.workspaceId,
    required this.relativePath,
    required this.windowId,
    required this.action,
  });
  final String workspaceId;
  final String relativePath;
  final String windowId;
  final DesktopNavigationAction action;
}

class DesktopNavigationReceipt {
  const DesktopNavigationReceipt._(
    this.target,
    this.requestId,
    this.status,
    this.errorCode,
  );
  final DesktopNavigationTarget target;
  final String requestId;
  final String status;
  final String? errorCode;
  bool get pending => status == 'accepted';
  bool get applied => status == 'applied';

  factory DesktopNavigationReceipt.parse(
    Map<String, Object?> raw,
    DesktopNavigationTarget target, {
    String? expectedRequestId,
    bool initial = false,
  }) {
    final id = raw['requestId'];
    final status = raw['status'];
    final error = raw['errorCode'];
    if (!validDesktopNavigationRequestId(id) ||
        (expectedRequestId != null && id != expectedRequestId) ||
        raw['workspaceId'] != target.workspaceId ||
        raw['relativePath'] != target.relativePath ||
        raw['windowId'] != target.windowId ||
        raw['action'] != target.action.wire ||
        !const {'accepted', 'applied', 'failed'}.contains(status) ||
        raw['applied'] != (status == 'applied') ||
        (initial && status != 'accepted') ||
        (status == 'failed'
            ? !validDesktopNavigationId(error)
            : error != null)) {
      throw const FormatException('Desktop navigation receipt differs');
    }
    return DesktopNavigationReceipt._(
      target,
      id as String,
      status as String,
      error as String?,
    );
  }
}

List<String> parseDesktopNavigationWindows(Object? raw) {
  if (raw is! List || raw.length > 32) {
    throw const FormatException('Invalid desktop windows');
  }
  final windows = <String>[];
  final seen = <String>{};
  for (final item in raw) {
    if (!validDesktopNavigationId(item) || !seen.add(item as String)) {
      throw const FormatException('Invalid desktop window identity');
    }
    windows.add(item);
  }
  return List.unmodifiable(windows);
}

String desktopNavigationWindowLabel(String id) {
  if (id.startsWith('native-')) return 'GPUI · $id';
  if (id.startsWith('classic-') || validDesktopNavigationRequestId(id)) {
    return 'Classic · $id';
  }
  return id;
}
