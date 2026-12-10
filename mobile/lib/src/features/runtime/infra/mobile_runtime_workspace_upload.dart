part of 'mobile_runtime_client.dart';

mixin MobileRuntimeWorkspaceUploadRequests {
  Set<String> get runtimeCapabilities;
  Future<Object?> request(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]);
  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]);

  bool get supportsWorkspaceUpload =>
      runtimeCapabilities.contains(mobileWorkspaceUploadCapability);

  Future<MobileWorkspaceUploadReview> reviewWorkspaceUpload({
    required String workspaceId,
    required String relativeDirectory,
    required String name,
    required int sizeBytes,
  }) async {
    if (!supportsWorkspaceUpload) {
      throw UnsupportedError('Update the paired Host for workspace imports.');
    }
    if (sizeBytes < 0 || sizeBytes > maxMobileWorkspaceUploadBytes) {
      throw ArgumentError('Upload size exceeds limit.');
    }
    final path = relativeDirectory.isEmpty ? name : '$relativeDirectory/$name';
    final response = await requestMap('mobile.workspaceUpload.review', {
      'workspaceId': workspaceId,
      'relativeDirectory': relativeDirectory,
      'name': name,
      'sizeBytes': sizeBytes,
    }, const Duration(seconds: 30));
    final token = response['token'];
    if (response['workspaceId'] != workspaceId ||
        response['relativePath'] != path ||
        response['sizeBytes'] != sizeBytes ||
        !_validUploadDigest(token) ||
        response['chunkBytes'] != mobileWorkspaceUploadChunkBytes ||
        response['maxFileBytes'] != maxMobileWorkspaceUploadBytes) {
      throw const FormatException('Invalid upload destination review.');
    }
    return MobileWorkspaceUploadReview(
      workspaceId: workspaceId,
      relativeDirectory: relativeDirectory,
      name: name,
      sizeBytes: sizeBytes,
      token: token as String,
    );
  }

  Future<MobileWorkspaceUploadReceipt> uploadWorkspaceFile({
    required MobileWorkspaceUploadReview review,
    required Stream<List<int>> Function() openRead,
    required bool Function() isCurrent,
    void Function(int received, int total)? onProgress,
    void Function()? onCommitting,
  }) async {
    if (!supportsWorkspaceUpload) {
      throw UnsupportedError('Update the paired Host for workspace imports.');
    }
    if (review.sizeBytes < 0 ||
        review.sizeBytes > maxMobileWorkspaceUploadBytes ||
        !_validUploadDigest(review.token)) {
      throw ArgumentError('Invalid upload review.');
    }
    void ensureCurrent() {
      if (!isCurrent()) throw const WorkspaceUploadCancelled();
    }

    ensureCurrent();
    String? uploadId;
    var committing = false;
    try {
      final start = await requestMap('mobile.workspaceUpload.start', {
        'workspaceId': review.workspaceId,
        'relativeDirectory': review.relativeDirectory,
        'name': review.name,
        'sizeBytes': review.sizeBytes,
        'expectedToken': review.token,
        'confirmed': true,
      }, const Duration(seconds: 30));
      final candidate = start['uploadId'];
      if (candidate is String &&
          RegExp(r'^[a-f0-9]{32}$').hasMatch(candidate)) {
        uploadId = candidate;
      }
      ensureCurrent();
      if (uploadId == null ||
          start['workspaceId'] != review.workspaceId ||
          start['relativePath'] != review.relativePath ||
          start['sizeBytes'] != review.sizeBytes ||
          start['token'] != review.token ||
          start['chunkBytes'] != mobileWorkspaceUploadChunkBytes ||
          start['maxFileBytes'] != maxMobileWorkspaceUploadBytes) {
        throw const FormatException('Invalid upload reservation.');
      }
      final digest = _WorkspaceUploadDigestSink();
      final hasher = upload_crypto.sha256.startChunkedConversion(digest);
      final buffer = Uint8List(mobileWorkspaceUploadChunkBytes);
      var buffered = 0;
      var offset = 0;
      Future<void> flush() async {
        if (buffered == 0) return;
        ensureCurrent();
        final chunk = Uint8List.sublistView(buffer, 0, buffered);
        hasher.add(chunk);
        final response = await requestMap('mobile.workspaceUpload.chunk', {
          'workspaceId': review.workspaceId,
          'uploadId': uploadId,
          'offset': offset,
          'dataBase64': base64Encode(chunk),
        }, const Duration(seconds: 30));
        ensureCurrent();
        if (response['uploadId'] != uploadId ||
            response['nextOffset'] != offset + buffered) {
          throw const FormatException('Invalid upload chunk acknowledgement.');
        }
        offset += buffered;
        buffered = 0;
        onProgress?.call(offset, review.sizeBytes);
      }

      await for (final bytes in openRead().timeout(
        const Duration(seconds: 30),
      )) {
        ensureCurrent();
        if (bytes.length > review.sizeBytes - offset - buffered ||
            bytes.any((b) => b < 0 || b > 255)) {
          throw const FormatException(
            'Local source changed or contains invalid bytes.',
          );
        }
        for (var start = 0; start < bytes.length;) {
          ensureCurrent();
          final count = min(buffer.length - buffered, bytes.length - start);
          buffer.setRange(buffered, buffered + count, bytes, start);
          buffered += count;
          start += count;
          if (buffered == buffer.length) await flush();
        }
      }
      await flush();
      ensureCurrent();
      if (offset != review.sizeBytes) {
        throw const FormatException('Local source length changed.');
      }
      hasher.close();
      final sha = digest.value!.toString();
      onCommitting?.call();
      ensureCurrent();
      committing = true;
      final response = await requestMap('mobile.workspaceUpload.complete', {
        'workspaceId': review.workspaceId,
        'uploadId': uploadId,
        'sha256': sha,
      }, const Duration(minutes: 2));
      ensureCurrent();
      if (response['uploadId'] != uploadId ||
          response['workspaceId'] != review.workspaceId ||
          response['relativePath'] != review.relativePath ||
          response['sizeBytes'] != review.sizeBytes ||
          response['sha256'] != sha ||
          response['created'] != true) {
        throw const WorkspaceUploadUnconfirmed();
      }
      uploadId = null;
      return MobileWorkspaceUploadReceipt(
        relativePath: review.relativePath,
        sizeBytes: review.sizeBytes,
        sha256: sha,
      );
    } on Object {
      if (committing) throw const WorkspaceUploadUnconfirmed();
      rethrow;
    } finally {
      if (uploadId != null) {
        try {
          await request('mobile.workspaceUpload.cancel', {
            'uploadId': uploadId,
          }, const Duration(seconds: 5));
        } on Object {
          // Host disconnect cleanup/expiry also retires its private reservation.
          // Never retry the mutation automatically.
        }
      }
    }
  }
}

bool _validUploadDigest(Object? value) =>
    value is String && RegExp(r'^[a-f0-9]{64}$').hasMatch(value);

class _WorkspaceUploadDigestSink implements Sink<upload_crypto.Digest> {
  upload_crypto.Digest? value;
  @override
  void add(upload_crypto.Digest data) => value = data;
  @override
  void close() {}
}
