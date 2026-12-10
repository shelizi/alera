// Optional integration smoke: dart run test/support/media_stream_decoder_smoke.dart
// Requires ffmpeg and ffprobe on PATH. Generates only synthetic local content.
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_media_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_media_stream.dart';

Future<ProcessResult> runTool(
  String program,
  List<String> args, {
  Uri? privateUri,
}) async {
  final result = await Process.run(program, args);
  if (result.exitCode != 0) {
    final error = result.stderr.toString();
    final detail = privateUri == null
        ? error
        : error.replaceAll(privateUri.toString(), '[local media]');
    throw StateError('$program failed: $detail');
  }
  return result;
}

/// Insert an inert free box immediately before the final MP4 moov box.
/// All sample data offsets remain unchanged; the decoder must seek to the
/// actual tail rather than download the intervening padding.
Future<File> makeLargeFixture(Directory temp) async {
  final original = File.fromUri(temp.uri.resolve('small.mp4'));
  await runTool('ffmpeg', [
    '-hide_banner',
    '-loglevel',
    'error',
    '-f',
    'lavfi',
    '-i',
    'testsrc2=size=320x180:rate=24',
    '-t',
    '3',
    '-c:v',
    'libx264',
    '-preset',
    'ultrafast',
    '-pix_fmt',
    'yuv420p',
    '-an',
    '-y',
    original.path,
  ]);
  final bytes = await original.readAsBytes();
  final data = ByteData.sublistView(bytes);
  var offset = 0;
  var moov = -1;
  while (offset + 8 <= bytes.length) {
    final size = data.getUint32(offset);
    if (size < 8 || offset + size > bytes.length) {
      throw StateError('Unexpected fixture MP4 box.');
    }
    final type = ascii.decode(bytes.sublist(offset + 4, offset + 8));
    if (type == 'moov') {
      if (offset + size != bytes.length) {
        throw StateError('Expected final moov box.');
      }
      moov = offset;
      break;
    }
    offset += size;
  }
  if (moov < 0) throw StateError('Fixture moov box missing.');
  const freeSize = 32 * 1024 * 1024;
  final header = ByteData(4)..setUint32(0, freeSize);
  final output = File.fromUri(temp.uri.resolve('large.mp4'));
  final writer = await output.open(mode: FileMode.write);
  try {
    await writer.writeFrom(bytes, 0, moov);
    await writer.writeFrom(header.buffer.asUint8List());
    await writer.writeFrom(ascii.encode('free'));
    await writer.setPosition(moov + freeSize);
    await writer.writeFrom(bytes, moov);
  } finally {
    await writer.close();
  }
  return output;
}

Future<void> main() async {
  final temp = await Directory.systemTemp.createTemp('alera-stream-smoke-');
  WorkspaceMediaStream? stream;
  var activeReads = 0;
  try {
    final file = await makeLargeFixture(temp);
    final size = await file.length();
    if (size <= maxWorkspaceMediaPreviewBytes) {
      throw StateError('Fixture is not large enough.');
    }
    var reads = 0;
    var transferred = 0;
    final offsets = <int>[];
    stream = await WorkspaceMediaStream.open(
      entry: MobileWorkspaceDirectoryEntry(
        name: 'large.mp4',
        relativePath: 'large.mp4',
        isDirectory: false,
        sizeBytes: size,
      ),
      isCurrent: () => true,
      read: (path, offset, length) async {
        if (path != 'large.mp4') throw StateError('Unexpected path.');
        activeReads++;
        RandomAccessFile? handle;
        try {
          handle = await file.open();
          await handle.setPosition(offset);
          final bytes = await handle.read(length);
          reads++;
          transferred += bytes.length;
          offsets.add(offset);
          return MobileWorkspaceFileRange(
            relativePath: path,
            offset: offset,
            nextOffset: offset + bytes.length,
            totalBytes: size,
            mimeType: 'video/mp4',
            isText: false,
            bytes: bytes,
          );
        } finally {
          try {
            await handle?.close();
          } finally {
            activeReads--;
          }
        }
      },
    );
    final uri = stream.uri;
    final probe = await runTool('ffprobe', [
      '-v',
      'error',
      '-show_entries',
      'format=duration,size:stream=codec_name,width,height',
      '-of',
      'json',
      uri.toString(),
    ], privateUri: uri);
    final metadata =
        jsonDecode(probe.stdout.toString()) as Map<String, dynamic>;
    final format = metadata['format'] as Map<String, dynamic>;
    final video =
        (metadata['streams'] as List<dynamic>).single as Map<String, dynamic>;
    if (video['codec_name'] != 'h264' ||
        video['width'] != 320 ||
        video['height'] != 180 ||
        double.parse(format['duration'] as String) != 3 ||
        int.parse(format['size'] as String) != size) {
      throw StateError('Decoder metadata differs from the fixture.');
    }
    await runTool('ffmpeg', [
      '-v',
      'error',
      '-ss',
      '2',
      '-i',
      uri.toString(),
      '-frames:v',
      '1',
      '-f',
      'null',
      '-',
    ], privateUri: uri);
    if (!offsets.any((offset) => offset > size ~/ 2) ||
        transferred >= size ~/ 2) {
      throw StateError(
        'Decoder did not seek efficiently: $transferred / $size.',
      );
    }
    stdout.writeln(
      jsonEncode({
        'codec': video['codec_name'],
        'width': video['width'],
        'height': video['height'],
        'duration_seconds': format['duration'],
        'seek_decode_at_seconds': 2,
        'file_bytes': size,
        'host_range_reads': reads,
        'host_transferred_bytes': transferred,
      }),
    );
  } finally {
    await stream?.dispose();
    // The stream invalidates immediately, but an already dispatched source
    // read can finish. Do not delete its synthetic fixture while it is open.
    for (var attempt = 0; activeReads > 0 && attempt < 200; attempt++) {
      await Future<void>.delayed(const Duration(milliseconds: 10));
    }
    await temp.delete(recursive: true);
  }
}
