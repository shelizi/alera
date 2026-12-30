import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_chat_platform.dart';

/// Reads the files of messages for one chat window.
class ManagementFileAccess {
  ManagementFileAccess({
    required this.platform,
    required this.local,
    required this.fetch,
  });

  /// Pictures above this are not loaded before somebody asks for them.
  static const unasked = 4 * 1024 * 1024;
  static const _kept = 12;

  final ManagementChatPlatform Function() platform;

  /// Paths belong to the computer of the Host, so a phone cannot read them.
  final bool local;

  /// Content from the Host, or null when it is larger than the limit.
  final Future<Uint8List?> Function(ManagementAttachment item, int limit) fetch;
  final _pictures = <String, Future<Uint8List?>>{};

  bool opens(ManagementAttachment item) =>
      !item.deleted &&
      (item.bytes != null || (local ? item.path != null : item.ref != null));

  /// The same for every row that shows it, so scrolling loads nothing twice.
  Future<Uint8List?> picture(ManagementAttachment item) {
    final key = '${item.messageId}/${item.ref}';
    final known = _pictures.remove(key);
    if (known != null) return _pictures[key] = known;
    if (_pictures.length >= _kept) _pictures.remove(_pictures.keys.first);
    final loading = fetch(item, unasked);
    loading.then<void>(
      (_) {},
      onError: (Object _) {
        if (identical(_pictures[key], loading)) _pictures.remove(key);
      },
    );
    return _pictures[key] = loading;
  }
}

/// Lets the files below it be opened.
class ManagementFileScope extends InheritedWidget {
  const ManagementFileScope({
    super.key,
    required this.access,
    this.onShown,
    required super.child,
  });
  final ManagementFileAccess access;

  /// Called when a file opened in a tab, for what lies over the tabs.
  final VoidCallback? onShown;

  static void shown(BuildContext context) => context
      .getInheritedWidgetOfExactType<ManagementFileScope>()
      ?.onShown
      ?.call();

  static ManagementFileAccess? of(BuildContext context, {bool listen = true}) =>
      (listen
              ? context
                    .dependOnInheritedWidgetOfExactType<ManagementFileScope>()
              : context.getInheritedWidgetOfExactType<ManagementFileScope>())
          ?.access;

  @override
  bool updateShouldNotify(ManagementFileScope old) => access != old.access;
}

const managementTextLimit = 1024 * 1024;

/// What [bytes] say, or null when they are no text. A cut may go through the
/// last character.
String? managementFileText(Uint8List bytes) {
  if (bytes.length >= 2 &&
      (bytes[0] == 0xff && bytes[1] == 0xfe ||
          bytes[0] == 0xfe && bytes[1] == 0xff)) {
    final data = ByteData.sublistView(bytes);
    final order = bytes[0] == 0xff ? Endian.little : Endian.big;
    return String.fromCharCodes([
      for (var i = 2; i + 1 < bytes.length; i += 2) data.getUint16(i, order),
    ]);
  }
  if (bytes.contains(0)) return null;
  for (var cut = 0; cut < 4 && cut <= bytes.length; cut++) {
    try {
      return utf8.decode(Uint8List.sublistView(bytes, 0, bytes.length - cut));
    } on FormatException {
      // Only the end may be broken.
    }
  }
  return null;
}

final _programs = RegExp(
  r'\.(exe|com|scr|pif|bat|cmd|ps1|psm1|vbs|vbe|js|jse|wsf|wsh|hta|msi|msix|'
  r'appx|msc|cpl|dll|lnk|url|reg|jar|app|command|tool|workflow|pkg|dmg|'
  r'desktop|appimage|sh|run|deb|rpm|scpt|inf|settingcontent-ms)$',
  caseSensitive: false,
);

/// Whether opening [path] with its program would run it. A click in a chat
/// must never start something that a message brought along.
bool managementFileRuns(String path, FileStat stat) =>
    _programs.hasMatch(path) ||
    !Platform.isWindows &&
        stat.type == FileSystemEntityType.file &&
        stat.mode & 0x49 != 0;
