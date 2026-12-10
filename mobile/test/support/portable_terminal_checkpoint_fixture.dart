import 'dart:convert';
import 'dart:io';

import 'package:xterm2/core.dart';

String checkpointFrame(Map<String, Object?> frame) =>
    base64.encode(zlib.encode(utf8.encode(jsonEncode(frame))));

Terminal checkpointTerminal() => Terminal(
  maxLines: 40000,
  preserveOrphanCombiningMarks: true,
  reflowWithHiddenCursor: true,
  allowITerm2ClipboardCapture: false,
  allowKittyClipboard: false,
);

final class PortableCheckpointFixture {
  PortableCheckpointFixture({bool alternate = true, int count = 1600}) {
    final history = List.generate(
      count,
      (i) =>
          '\x1b[38;5;123mrow-$i 中文😀 e\u0301 ${'long ' * (i % 16)}\x1b[0m\r\n',
    ).join();
    recording =
        '$history\x1b[?2004h\x1b[?1h\x1b[>1u\x1b]2;專案\x07'
        '${alternate ? '\x1b[?1049h\x1b[3;5Hworking\x1b7' : 'prompt> '}';
    reference = checkpointTerminal()
      ..resize(80, 24)
      ..write(recording);
    state = reference.exportPortableCheckpoint()!;
    envelope = {
      'version': terminalPortableCheckpointVersion,
      'windowId': 'window-1',
      'instanceId': 3,
      'startCursor': 0,
      'endCursor': utf8.encode(recording).length,
      'mainStart': state['mainStart'],
      'mainTotal': state['mainTotal'],
      'cols': 80,
      'rows': 24,
      'frame': checkpointFrame(state),
    };
  }
  late final String recording;
  late final Terminal reference;
  late final Map<String, Object?> state, envelope;
  int requests = 0;
  int get before => state['mainStart'] as int;
  int get outputCursor => envelope['endCursor'] as int;
  Map<String, Object?> page(int cursor) {
    requests++;
    final page = reference.exportPortableHistoryPage(cursor);
    return {
      'version': terminalPortableCheckpointVersion,
      'encoding': 'portableCellsV1',
      'windowId': envelope['windowId'],
      'instanceId': envelope['instanceId'],
      'mainStart': state['mainStart'],
      'mainTotal': state['mainTotal'],
      'startRow': page['start'],
      'endRow': page['end'],
      'hasEarlier': page['start'] != 0,
      'frame': checkpointFrame(page),
    };
  }

  void dispose() => reference.dispose();
}
