import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_media_preview.dart';

const maxWorkspaceMediaStreamCacheBytes = 4 * 1024 * 1024;
const maxWorkspaceMediaStreamHostReads = 16384;
const maxWorkspaceMediaStreamResponses = 3;

typedef _MediaRange = ({int start, int end});

/// A native player can seek using ordinary HTTP byte ranges, while all remote
/// file access stays in the authenticated workspace client. This server is
/// scoped to one verified file, listens only on IPv4 loopback, and uses an
/// unguessable, route-local URL. It never accepts a Host URL or file path from
/// an HTTP request. No complete media file is persisted to disk.
class WorkspaceMediaStream {
  WorkspaceMediaStream._(
    this.entry,
    this.format,
    this._read,
    this._isCurrent,
    this._maxHostReads,
    this._onFailure,
  );

  final MobileWorkspaceDirectoryEntry entry;
  final WorkspaceMediaFormat format;
  final WorkspaceMediaRead _read;
  final bool Function() _isCurrent;
  final int _maxHostReads;
  final void Function()? _onFailure;
  final _cache = <int, Uint8List>{};
  final _pending = <int, Future<Uint8List>>{};
  final _sockets = <Socket>{};
  HttpServer? _server;
  Uri? _uri;
  String? _mime;
  int _cacheBytes = 0;
  int _hostReads = 0;
  int _activeResponses = 0;
  bool _closed = false;
  Future<void>? _closing;

  Uri get uri => _uri ?? (throw StateError('Media stream is not open.'));
  bool get _active => !_closed && _isCurrent();

  /// Prime and verify the first chunk before exposing the loopback endpoint.
  /// Later ranges are aligned to the Host's existing 256 KiB read limit.
  static Future<WorkspaceMediaStream> open({
    required MobileWorkspaceDirectoryEntry entry,
    required WorkspaceMediaRead read,
    required bool Function() isCurrent,
    void Function()? onFailure,
    int maxHostReads = maxWorkspaceMediaStreamHostReads,
  }) async {
    final format = WorkspaceMediaFormat.forPath(entry.relativePath);
    if (maxHostReads <= 0 || maxHostReads > maxWorkspaceMediaStreamHostReads) {
      throw ArgumentError.value(maxHostReads, 'maxHostReads');
    }
    if (format == null ||
        entry.isDirectory ||
        entry.sizeBytes <= 0 ||
        entry.sizeBytes > maxWorkspaceMediaStreamBytes ||
        !isCurrent()) {
      throw StateError('Media stream is unavailable.');
    }
    final stream = WorkspaceMediaStream._(
      entry,
      format,
      read,
      isCurrent,
      maxHostReads,
      onFailure,
    );
    try {
      await stream._chunk(0);
      stream._ensureActive();
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      stream._server = server;
      stream._ensureActive();
      server.idleTimeout = const Duration(seconds: 15);
      server.autoCompress = false;
      final random = math.Random.secure();
      final token = base64UrlEncode(
        List<int>.generate(32, (_) => random.nextInt(256)),
      ).replaceAll('=', '');
      stream._uri = Uri(
        scheme: 'http',
        host: InternetAddress.loopbackIPv4.address,
        port: server.port,
        pathSegments: [token, 'preview.${format.extension}'],
      );
      server.listen(
        (request) => unawaited(stream._serve(request)),
        onError: (Object _) => stream._fail(),
      );
      return stream;
    } on Object {
      await stream.dispose();
      rethrow;
    }
  }

  void _ensureActive() {
    if (!_active) throw StateError('Media stream is retired.');
  }

  Future<Uint8List> _chunk(int offset, [bool Function()? alive]) async {
    while (true) {
      _ensureActive();
      if (alive != null && !alive()) {
        throw StateError('Media response was abandoned.');
      }
      final hit = _cache.remove(offset);
      if (hit != null) {
        _cache[offset] = hit;
        return hit;
      }
      final pending = _pending[offset];
      if (pending != null) return pending;
      // A retired socket can still have one unresolved Host RPC. Independently
      // bound actual Host reads while allowing new native requests to take its slot.
      if (_pending.length >= maxWorkspaceMediaStreamResponses) {
        await Future.any(
          _pending.values.map(
            (read) =>
                read.then<void>((_) {}, onError: (Object _, StackTrace _) {}),
          ),
        );
        continue;
      }
      final future = _fetch(offset);
      _pending[offset] = future;
      try {
        return await future;
      } finally {
        if (identical(_pending[offset], future)) _pending.remove(offset);
      }
    }
  }

  Future<Uint8List> _fetch(int offset) async {
    try {
      _ensureActive();
      if (offset < 0 ||
          offset >= entry.sizeBytes ||
          offset % maxMobileWorkspaceFileRangeBytes != 0 ||
          _hostReads >= _maxHostReads) {
        throw StateError('Media stream range or transfer budget exceeded.');
      }
      _hostReads++;
      final length = math.min(
        maxMobileWorkspaceFileRangeBytes,
        entry.sizeBytes - offset,
      );
      final page = await _read(
        entry.relativePath,
        offset,
        length,
      ).timeout(const Duration(seconds: 20));
      _ensureActive();
      validateWorkspaceMediaRange(
        entry: entry,
        format: format,
        page: page,
        offset: offset,
        length: length,
        previousMime: _mime,
      );
      _mime = page.mimeType;
      final bytes = Uint8List.fromList(page.bytes);
      while (_cacheBytes + bytes.length > maxWorkspaceMediaStreamCacheBytes &&
          _cache.isNotEmpty) {
        _cacheBytes -= _cache.remove(_cache.keys.first)!.length;
      }
      _cache[offset] = bytes;
      _cacheBytes += bytes.length;
      return bytes;
    } on Object {
      if (_server != null && _active) _fail();
      rethrow;
    }
  }

  void _fail() {
    if (!_active) return;
    unawaited(dispose().catchError((Object _) {}));
    _onFailure?.call();
  }

  Future<void> dispose() {
    final existing = _closing;
    if (existing != null) return existing;
    _closed = true;
    _cache.clear();
    _cacheBytes = 0;
    for (final socket in _sockets.toList()) {
      socket.destroy();
    }
    _sockets.clear();
    final server = _server;
    _server = null;
    return _closing = server == null
        ? Future<void>.value()
        : server.close(force: true).then<void>((_) {});
  }

  _MediaRange? _parseRange(List<String> values) {
    if (values.length != 1) return null;
    final match = RegExp(r'^bytes=(\d{0,12})-(\d{0,12})$')
        .firstMatch(values.single);
    if (match == null) return null;
    final first = match.group(1)!;
    final last = match.group(2)!;
    final size = entry.sizeBytes;
    if (first.isEmpty) {
      final suffix = int.tryParse(last);
      if (suffix == null || suffix <= 0) return null;
      return (start: math.max(0, size - suffix), end: size - 1);
    }
    final start = int.tryParse(first);
    final end = last.isEmpty ? size - 1 : int.tryParse(last);
    if (start == null || end == null || start >= size || end < start) {
      return null;
    }
    return (start: start, end: math.min(end, size - 1));
  }

  Future<bool> _writeBody(
    Socket socket,
    _MediaRange range,
    bool Function() alive,
  ) async {
    var offset = range.start;
    while (offset <= range.end && alive()) {
      _ensureActive();
      final chunkOffset = offset - offset % maxMobileWorkspaceFileRangeBytes;
      final chunk = await _chunk(chunkOffset, alive);
      _ensureActive();
      if (!alive()) return false;
      final start = offset - chunkOffset;
      final length = math.min(chunk.length - start, range.end - offset + 1);
      socket.add(Uint8List.sublistView(chunk, start, start + length));
      // Wait for the socket consumer before requesting the next Host chunk.
      await socket.flush().timeout(const Duration(seconds: 20));
      offset += length;
    }
    return offset > range.end;
  }

  Future<void> _serve(HttpRequest request) async {
    final response = request.response;
    var counted = false;
    var abandoned = false;
    var detached = false;
    var complete = false;
    Socket? socket;
    StreamSubscription<Uint8List>? input;
    void releaseSlot() {
      if (!counted) return;
      counted = false;
      _activeResponses--;
    }

    // Observe socket errors even if they occur before a body is installed.
    unawaited(
      response.done.then<void>(
        (_) {
          if (!detached) {
            abandoned = true;
            releaseSlot();
          }
        },
        onError: (Object _, StackTrace _) {
          if (!detached) {
            abandoned = true;
            releaseSlot();
          }
        },
      ),
    );
    try {
      response.headers.set(HttpHeaders.cacheControlHeader, 'no-store');
      response.headers.set('X-Content-Type-Options', 'nosniff');
      response.persistentConnection = false;
      if (!_active) {
        response.statusCode = HttpStatus.gone;
        return;
      }
      final target = uri;
      if (request.uri.path != target.path ||
          request.uri.hasQuery ||
          request.headers.value(HttpHeaders.hostHeader) != target.authority ||
          request.headers['origin'] != null) {
        response.statusCode = HttpStatus.notFound;
        return;
      }
      if (request.method != 'GET' && request.method != 'HEAD') {
        response.statusCode = HttpStatus.methodNotAllowed;
        response.headers.set('Allow', 'GET, HEAD');
        return;
      }
      if (request.contentLength > 0 ||
          request.headers[HttpHeaders.transferEncodingHeader] != null) {
        response.statusCode = HttpStatus.badRequest;
        return;
      }
      response.headers.set(HttpHeaders.acceptRangesHeader, 'bytes');
      response.headers.contentType = ContentType.parse(format.mimeType);
      final size = entry.sizeBytes;
      if (request.method == 'HEAD') {
        response.contentLength = size;
        return;
      }
      final header = request.headers[HttpHeaders.rangeHeader];
      final range = header == null
          ? (start: 0, end: size - 1)
          : _parseRange(header);
      if (range == null) {
        response.statusCode = HttpStatus.requestedRangeNotSatisfiable;
        response.headers.set(HttpHeaders.contentRangeHeader, 'bytes */$size');
        return;
      }
      if (_activeResponses >= maxWorkspaceMediaStreamResponses) {
        response.statusCode = HttpStatus.serviceUnavailable;
        return;
      }
      _activeResponses++;
      counted = true;
      if (header != null) {
        response.statusCode = HttpStatus.partialContent;
        response.headers.set(
          HttpHeaders.contentRangeHeader,
          'bytes ${range.start}-${range.end}/$size',
        );
      }
      response.contentLength = range.end - range.start + 1;
      response.bufferOutput = false;
      // HttpResponse does not reliably report an abandoned, open-ended GET
      // when the native player seeks on another socket. Own this one-response
      // socket explicitly and observe peer EOF even while a Host RPC is pending.
      detached = true;
      final bodySocket = await response.detachSocket();
      socket = bodySocket;
      _ensureActive();
      _sockets.add(bodySocket);
      void abandon() {
        abandoned = true;
        _sockets.remove(bodySocket);
        bodySocket.destroy();
        releaseSlot();
      }

      input = bodySocket.listen(
        (_) => abandon(),
        onError: (Object _, StackTrace _) => abandon(),
        onDone: abandon,
        cancelOnError: true,
      );
      unawaited(
        bodySocket.done.then<void>(
          (_) {},
          onError: (Object _, StackTrace _) => abandon(),
        ),
      );
      complete = await _writeBody(
        bodySocket,
        range,
        () => !abandoned && _active,
      );
    } on Object {
      // Native players routinely abandon old range requests when seeking.
      // A malformed Host range instead retires the entire stream in _fetch.
    } finally {
      // No more Host chunks can be requested by this response. A failed
      // socket may leave close() pending; don't let it consume an active slot.
      releaseSlot();
      try {
        if (socket != null) {
          _sockets.remove(socket);
          if (complete && !abandoned) {
            await socket.close().timeout(const Duration(seconds: 5));
          }
        } else if (!detached) {
          await response.close().timeout(const Duration(seconds: 5));
        }
      } on Object {
        // The socket may have already closed during a seek or retirement.
      } finally {
        socket?.destroy();
        await input?.cancel();
      }
    }
  }
}
