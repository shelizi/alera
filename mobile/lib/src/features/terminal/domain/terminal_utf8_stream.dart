import 'dart:convert';

/// Decodes a live PTY stream without corrupting characters split over frames.
class TerminalUtf8Stream {
  final StringBuffer _decoded = StringBuffer();
  late ByteConversionSink _sink = _open();

  String decode(List<int> bytes) {
    _sink.add(bytes);
    final text = _decoded.toString();
    _decoded.clear();
    return text;
  }

  /// Discard any incomplete character when a replacement snapshot starts.
  void reset() {
    _decoded.clear();
    _sink = _open();
  }

  ByteConversionSink _open() => const Utf8Decoder(allowMalformed: true)
      .startChunkedConversion(StringConversionSink.fromStringSink(_decoded));
}
