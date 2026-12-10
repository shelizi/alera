import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_media_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_media_stream.dart';
import 'package:test/test.dart';

const chunk = maxMobileWorkspaceFileRangeBytes;
const large = 128 * 1024 * 1024 + 31;

MobileWorkspaceDirectoryEntry media(
  int size, {
  String path = 'assets/clip.mp4',
  bool folder = false,
}) => MobileWorkspaceDirectoryEntry(
  name: path.split('/').last,
  relativePath: path,
  isDirectory: folder,
  sizeBytes: size,
);

Uint8List expectedBytes(int offset, int count) {
  final bytes = Uint8List(count);
  for (var i = 0; i < count; i++) {
    bytes[i] = ((offset + i) % 251 + (offset + i) ~/ chunk) % 256;
  }
  const header = [0, 0, 0, 20, 102, 116, 121, 112, 105, 115, 111, 109];
  for (var i = 0; i < header.length; i++) {
    final pos = i - offset;
    if (pos >= 0 && pos < count) bytes[pos] = header[i];
  }
  return bytes;
}

class _Host {
  _Host(this.size);
  final int size;
  final reads = <(int, int)>[];
  Future<void> Function(int)? gate;
  bool changed = false;
  bool badHeader = false;
  Future<MobileWorkspaceFileRange> read(
    String path,
    int offset,
    int count,
  ) async {
    expect(path, 'assets/clip.mp4');
    expect(count, inInclusiveRange(1, chunk));
    expect(offset % chunk, 0);
    reads.add((offset, count));
    await gate?.call(offset);
    final bytes = expectedBytes(offset, count);
    if (badHeader && offset == 0) bytes[4] = 0;
    return MobileWorkspaceFileRange(
      relativePath: path,
      offset: offset,
      nextOffset: offset + count,
      totalBytes: changed ? size + 1 : size,
      mimeType: 'video/mp4',
      isText: false,
      bytes: bytes,
    );
  }
}

typedef _Reply = ({
  int status,
  String? range,
  int length,
  String? mime,
  String? acceptRanges,
  String? cache,
  Uint8List bytes,
});

void main() {
  late HttpClient client;
  final streams = <WorkspaceMediaStream>[];

  setUp(() {
    client = HttpClient()..findProxy = (_) => 'DIRECT';
    client.connectionTimeout = const Duration(seconds: 2);
  });
  tearDown(() async {
    client.close(force: true);
    for (final stream in streams) {
      await stream.dispose();
    }
    streams.clear();
  });

  Future<WorkspaceMediaStream> open(
    _Host host, {
    bool Function()? current,
    void Function()? onFailure,
    int maxReads = maxWorkspaceMediaStreamHostReads,
  }) async {
    final stream = await WorkspaceMediaStream.open(
      entry: media(host.size),
      read: host.read,
      isCurrent: current ?? () => true,
      onFailure: onFailure,
      maxHostReads: maxReads,
    );
    streams.add(stream);
    return stream;
  }

  Future<_Reply> request(
    Uri uri, {
    String method = 'GET',
    String? range,
    String? host,
    String? origin,
  }) async {
    final req = await client.openUrl(method, uri);
    if (range != null) req.headers.set(HttpHeaders.rangeHeader, range);
    if (host != null) req.headers.set(HttpHeaders.hostHeader, host);
    if (origin != null) req.headers.set('origin', origin);
    final res = await req.close();
    final bytes = await res.fold<BytesBuilder>(
      BytesBuilder(copy: false),
      (builder, data) => builder..add(data),
    );
    return (
      status: res.statusCode,
      range: res.headers.value(HttpHeaders.contentRangeHeader),
      length: res.contentLength,
      mime: res.headers.contentType?.mimeType,
      acceptRanges: res.headers.value('accept-ranges'),
      cache: res.headers.value(HttpHeaders.cacheControlHeader),
      bytes: bytes.takeBytes(),
    );
  }

  test(
    '128 MiB stream opens with one chunk and seeks directly to tail',
    () async {
      final host = _Host(large);
      final stream = await open(host);
      expect(stream.uri.scheme, 'http');
      expect(stream.uri.host, '127.0.0.1');
      expect(stream.uri.pathSegments.first.length, 43);
      expect(host.reads, [(0, chunk)]);
      final head = await request(stream.uri, method: 'HEAD');
      expect(head.status, 200);
      expect(head.length, large);
      expect(head.mime, 'video/mp4');
      expect(head.acceptRanges, 'bytes');
      expect(head.cache, 'no-store');
      expect(head.bytes, isEmpty);
      expect(host.reads.length, 1);
      final tail = await request(stream.uri, range: 'bytes=-21');
      expect(tail.status, 206);
      expect(tail.range, 'bytes ${large - 21}-${large - 1}/$large');
      expect(tail.bytes, expectedBytes(large - 21, 21));
      expect(host.reads, [(0, chunk), (large - 31, 31)]);
      final repeat = await request(stream.uri, range: 'bytes=-21');
      expect(repeat.bytes, tail.bytes);
      expect(host.reads.length, 2);
    },
  );

  test('cross-boundary range and range clamping return exact bytes', () async {
    final host = _Host(chunk * 2 + 23);
    final stream = await open(host);
    final from = chunk - 7;
    final to = chunk + 15;
    final reply = await request(stream.uri, range: 'bytes=$from-$to');
    expect(reply.status, 206);
    expect(reply.length, 23);
    expect(reply.bytes, expectedBytes(from, 23));
    expect(host.reads, [(0, chunk), (chunk, chunk)]);
    final tail = await request(
      stream.uri,
      range: 'bytes=${chunk * 2}-999999999',
    );
    expect(tail.length, 23);
    expect(tail.bytes, expectedBytes(chunk * 2, 23));
  });

  test('full and open-ended GET retain HTTP length semantics', () async {
    final host = _Host(chunk + 53);
    final stream = await open(host);
    final whole = await request(stream.uri);
    expect(whole.status, 200);
    expect(whole.range, isNull);
    expect(whole.length, host.size);
    expect(whole.bytes, expectedBytes(0, host.size));
    final tail = await request(stream.uri, range: 'bytes=$chunk-');
    expect(tail.status, 206);
    expect(tail.bytes, expectedBytes(chunk, 53));
    expect(host.reads.length, 2);
  });

  test('open-ended stream delivers first chunk while subsequent Host data is blocked', () async {
    final host = _Host(large);
    final stream = await open(host);
    final requested = Completer<void>();
    final release = Completer<void>();
    host.gate = (offset) async {
      if (!requested.isCompleted) requested.complete();
      await release.future;
    };
    final req = await client.getUrl(stream.uri);
    req.headers.set(HttpHeaders.rangeHeader, 'bytes=0-');
    final res = await req.close().timeout(const Duration(seconds: 5));
    expect(res.statusCode, 206);
    expect(res.contentLength, large);
    final first = Completer<List<int>>();
    final subscription = res.listen((data) {
      if (!first.isCompleted) first.complete(data);
    }, onError: (Object _) {});
    try {
      final prefix = await first.future.timeout(const Duration(seconds: 5));
      expect(prefix, expectedBytes(0, prefix.length));
      await requested.future.timeout(const Duration(seconds: 5));
      expect(host.reads, [(0, chunk), (chunk, chunk)]);
    } finally {
      await stream.dispose();
      release.complete();
      await subscription.cancel();
    }
  });

  test('limits concurrent uncached range requests to three', () async {
    final host = _Host(large);
    final stream = await open(host);
    final started = Completer<void>();
    final release = Completer<void>();
    host.gate = (_) async {
      if (host.reads.length == maxWorkspaceMediaStreamResponses + 1) {
        started.complete();
      }
      await release.future;
    };
    final requests = List.generate(maxWorkspaceMediaStreamResponses, (index) {
      final offset = (index + 1) * chunk;
      return request(stream.uri, range: 'bytes=$offset-$offset');
    });
    try {
      await started.future.timeout(const Duration(seconds: 5));
      final offset = (maxWorkspaceMediaStreamResponses + 1) * chunk;
      final refused = await request(stream.uri, range: 'bytes=$offset-$offset');
      expect(refused.status, 503);
      expect(host.reads.length, maxWorkspaceMediaStreamResponses + 1);
    } finally {
      release.complete();
      final results = await Future.wait(requests);
      expect(results.every((reply) => reply.status == 206), isTrue);
    }
  });

  test(
    'wrong capability, Host header, origin, query and method never read file',
    () async {
      final host = _Host(large);
      final stream = await open(host);
      final wrong = stream.uri.replace(path: '/wrong/preview.mp4');
      expect((await request(wrong)).status, 404);
      expect(
        (await request(stream.uri, host: 'untrusted.example')).status,
        404,
      );
      expect(
        (await request(stream.uri, origin: 'https://untrusted.example')).status,
        404,
      );
      expect(
        (await request(stream.uri.replace(query: 'file=other'))).status,
        404,
      );
      expect((await request(stream.uri, method: 'POST')).status, 405);
      expect(host.reads.length, 1);
    },
  );

  test(
    'malformed, multiple, and unsatisfiable ranges never read file',
    () async {
      final host = _Host(large);
      final stream = await open(host);
      for (final range in [
        'bytes=-0',
        'bytes=-',
        'bytes=2-1',
        'bytes=$large-',
        'bytes=0-1,9-10',
        'items=0-1',
        'bytes=999999999999999999999-',
      ]) {
        final reply = await request(stream.uri, range: range);
        expect(reply.status, 416, reason: range);
        expect(reply.range, 'bytes */$large');
        expect(reply.bytes, isEmpty);
      }
      expect(host.reads.length, 1);
    },
  );

  test('4 MiB LRU evicts old chunks and coalesces repeat seek reads', () async {
    final host = _Host(large);
    final stream = await open(host);
    final pages = maxWorkspaceMediaStreamCacheBytes ~/ chunk;
    for (var page = 1; page <= pages; page++) {
      final start = page * chunk;
      expect(
        (await request(stream.uri, range: 'bytes=$start-$start')).bytes,
        expectedBytes(start, 1),
      );
    }
    expect(host.reads.length, pages + 1);
    final last = pages * chunk;
    await request(stream.uri, range: 'bytes=$last-$last');
    expect(host.reads.length, pages + 1);
    await request(stream.uri, range: 'bytes=0-0');
    expect(host.reads.length, pages + 2);
  });

  test(
    'parallel seeks of the same uncached page share one Host request',
    () async {
      final host = _Host(large);
      final stream = await open(host);
      final started = Completer<void>();
      final release = Completer<void>();
      host.gate = (offset) async {
        if (!started.isCompleted) started.complete();
        await release.future;
      };
      final a = request(stream.uri, range: 'bytes=$chunk-$chunk');
      await started.future;
      final b = request(stream.uri, range: 'bytes=${chunk + 7}-${chunk + 7}');
      // Let the second request reach the endpoint while the first is pending.
      await Future<void>.delayed(const Duration(milliseconds: 60));
      release.complete();
      final results = await Future.wait([a, b]);
      expect(results[0].bytes, expectedBytes(chunk, 1));
      expect(results[1].bytes, expectedBytes(chunk + 7, 1));
      expect(host.reads, [(0, chunk), (chunk, chunk)]);
    },
  );

  test(
    'scope retirement refuses cached and uncached reads and closes endpoint',
    () async {
      final host = _Host(large);
      var current = true;
      final stream = await open(host, current: () => current);
      current = false;
      expect((await request(stream.uri, range: 'bytes=0-0')).status, 410);
      expect(
        (await request(stream.uri, range: 'bytes=$chunk-$chunk')).status,
        410,
      );
      expect(host.reads.length, 1);
      await stream.dispose();
      await stream.dispose();
      await expectLater(request(stream.uri), throwsA(isA<SocketException>()));
    },
  );

  test(
    'connection changes during an in-flight range cannot return old bytes',
    () async {
      final host = _Host(large);
      var current = true;
      final stream = await open(host, current: () => current);
      final started = Completer<void>();
      final release = Completer<void>();
      host.gate = (_) async {
        started.complete();
        await release.future;
      };
      final response = request(stream.uri, range: 'bytes=$chunk-$chunk');
      final result = response.then<bool>(
        (reply) => reply.bytes.isEmpty,
        onError: (Object _) => true,
      );
      await started.future;
      current = false;
      await stream.dispose();
      release.complete();
      expect(await result, isTrue);
      expect(host.reads.length, 2);
    },
  );

  test('changed Host range retires endpoint, fails once, never serves cached bytes', () async {
    final host = _Host(large);
    var failures = 0;
    final stream = await open(host, onFailure: () => failures++);
    host.changed = true;
    await expectLater(
      request(stream.uri, range: 'bytes=$chunk-$chunk'),
      throwsA(anything),
    );
    expect(failures, 1);
    expect(host.reads.length, 2);
    await expectLater(
      request(stream.uri, range: 'bytes=0-0'),
      throwsA(anything),
    );
    expect(failures, 1);
  });

  test('transfer budget is enforced before additional Host read', () async {
    final host = _Host(large);
    var failures = 0;
    final stream = await open(host, maxReads: 1, onFailure: () => failures++);
    await expectLater(
      request(stream.uri, range: 'bytes=$chunk-$chunk'),
      throwsA(anything),
    );
    expect(host.reads, [(0, chunk)]);
    expect(failures, 1);
  });

  test(
    'oversize, empty, unsupported and directory entries fail before reading',
    () async {
      for (final entry in [
        media(maxWorkspaceMediaStreamBytes + 1),
        media(0),
        media(100, path: 'a.pdf'),
        media(100, folder: true),
      ]) {
        await expectLater(
          WorkspaceMediaStream.open(
            entry: entry,
            read: (_, _, _) async => throw TestFailure('Unexpected read'),
            isCurrent: () => true,
          ),
          throwsStateError,
        );
      }
    },
  );

  test('invalid container fails before binding a local endpoint', () async {
    final host = _Host(large)..badHeader = true;
    await expectLater(open(host), throwsFormatException);
    expect(host.reads.length, 1);
  });
}
