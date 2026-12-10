/// Incremental allowlist for retaining a detached, fully drained emulator.
///
/// Only display-local VT operations and complete UTF-8 scalars qualify.
/// Unknown commands, queries, OSC/DCS, timers, focus reports, clipboard
/// access and geometry-changing modes fail closed. A partial escape/scalar
/// may span transport frames, but it must finish before ownership transfers.
class TerminalReplaySafetyScanner {
  TerminalReplaySafetyScanner({
    this.allowHistoricalEffects = false,
    this.allowLiveTuiDisplayEffects = false,
  });

  /// The worker has consumed these bounded effects without external
  /// callbacks. This policy is never used for live input or live output.
  final bool allowHistoricalEffects;

  /// Closed title/synchronized-update sequences are display-only. Queries
  /// and other external effects remain forbidden on the live path.
  final bool allowLiveTuiDisplayEffects;
  bool get _allowTuiDisplayEffects =>
      allowHistoricalEffects || allowLiveTuiDisplayEffects;

  static const _plainFinals = <int>{
    0x40, // insert characters
    0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
    0x49, 0x4a, 0x4b, 0x4c, 0x4d,
    0x50, 0x53, 0x54, 0x58, 0x5a,
    0x60, 0x61, 0x64, 0x65, 0x66, 0x67,
    0x6d, 0x72, 0x73, 0x75,
  };
  static const _decModes = <int>{
    1,
    6,
    7,
    9,
    12,
    13,
    25,
    45,
    47,
    66,
    67,
    69,
    1000,
    1002,
    1003,
    1005,
    1006,
    1007,
    1015,
    1016,
    1047,
    1048,
    1049,
    2004,
  };
  static const _ansiModes = <int>{4, 20};
  static const _shortEscapes = <int>{
    0x37, 0x38, // save/restore cursor
    0x44, 0x45, 0x48, 0x4d, // index, next line, tab set, reverse index
    0x3d, 0x3e, // application/normal keypad
  };

  _ScanState _state = .ground;
  bool _valid = true;
  int _remaining = 0;
  int _scalar = 0;
  int _minimum = 0;
  int _parameterBytes = 0;
  int _value = 0;
  bool _digits = false;
  bool _private = false;
  bool _colon = false;
  bool _separator = false;
  bool _space = false;
  bool _modesAllowed = true;
  bool _synchronized = false;
  int _titleBytes = 0;
  _ScanState _utf8ReturnState = .ground;

  bool get isComplete =>
      _valid && _state == _ScanState.ground && !_synchronized;

  /// True means the stream is still eligible, not necessarily complete.
  bool add(List<int> bytes, {int start = 0}) {
    if (!_valid) return false;
    RangeError.checkValueInInterval(start, 0, bytes.length, 'start');
    for (var i = start; i < bytes.length; i++) {
      if (!_accept(bytes[i])) {
        _valid = false;
        return false;
      }
    }
    return true;
  }

  bool _accept(int byte) {
    switch (_state) {
      case _ScanState.utf8:
        if (byte < 0x80 || byte > 0xbf) return false;
        _scalar = (_scalar << 6) | (byte & 0x3f);
        if (_utf8ReturnState == .title && ++_titleBytes > 4096) return false;
        if (--_remaining > 0) return true;
        _state = _utf8ReturnState;
        return _scalar >= _minimum &&
            _scalar <= 0x10ffff &&
            !(_scalar >= 0xd800 && _scalar <= 0xdfff) &&
            !(_scalar >= 0x80 && _scalar <= 0x9f);
      case _ScanState.escape:
        if (byte == 0x5b) {
          _beginCsi();
          return true;
        }
        if (_allowTuiDisplayEffects && byte == 0x5d) {
          _state = .titleKind;
          _titleBytes = 0;
          return true;
        }
        if (byte == 0x28 || byte == 0x29) {
          _state = .charset;
          return true;
        }
        if (!_shortEscapes.contains(byte)) return false;
        _state = .ground;
        return true;
      case _ScanState.charset:
        // ASCII, UK, and DEC special graphics designation, G0/G1 only.
        if (byte != 0x42 && byte != 0x41 && byte != 0x30) return false;
        _state = .ground;
        return true;
      case _ScanState.csi:
        return _acceptCsi(byte);
      case _ScanState.titleKind:
        if (byte != 0x30 && byte != 0x31 && byte != 0x32) return false;
        _state = .titleSeparator;
        return true;
      case _ScanState.titleSeparator:
        if (byte != 0x3b) return false;
        _state = .title;
        return true;
      case _ScanState.title:
        if (byte == 0x07) {
          _state = .ground;
          return true;
        }
        if (byte == 0x1b) {
          _state = .titleEnd;
          return true;
        }
        if (++_titleBytes > 4096) return false;
        if (byte >= 0x20 && byte <= 0x7e) return true;
        return _startUtf8(byte, .title);
      case _ScanState.titleEnd:
        if (byte != 0x5c) return false;
        _state = .ground;
        return true;
      case _ScanState.ground:
        if ((byte >= 0x20 && byte <= 0x7e) ||
            byte == 0x08 ||
            byte == 0x09 ||
            byte == 0x0a ||
            byte == 0x0b ||
            byte == 0x0c ||
            byte == 0x0d ||
            byte == 0x0e ||
            byte == 0x0f) {
          return true;
        }
        if (byte == 0x1b) {
          _state = .escape;
          return true;
        }
        return _startUtf8(byte, .ground);
    }
  }

  bool _startUtf8(int byte, _ScanState returnState) {
    if (byte >= 0xc2 && byte <= 0xdf) {
      _remaining = 1;
      _minimum = 0x80;
      _scalar = byte & 0x1f;
    } else if (byte >= 0xe0 && byte <= 0xef) {
      _remaining = 2;
      _minimum = 0x800;
      _scalar = byte & 0x0f;
    } else if (byte >= 0xf0 && byte <= 0xf4) {
      _remaining = 3;
      _minimum = 0x10000;
      _scalar = byte & 0x07;
    } else {
      return false;
    }
    _state = .utf8;
    _utf8ReturnState = returnState;
    return true;
  }

  void _beginCsi() {
    _state = .csi;
    _parameterBytes = 0;
    _value = 0;
    _digits = false;
    _private = false;
    _colon = false;
    _separator = false;
    _space = false;
    _modesAllowed = true;
  }

  bool get _modeAllowed =>
      _digits && (_private ? _decModes : _ansiModes).contains(_value);

  bool _acceptCsi(int byte) {
    if (byte >= 0x40 && byte <= 0x7e) {
      _state = .ground;
      if (byte == 0x68 || byte == 0x6c) {
        if (_allowTuiDisplayEffects &&
            _private &&
            _digits &&
            !_separator &&
            !_colon &&
            !_space &&
            _value == 2026) {
          _synchronized = byte == 0x68;
          return true;
        }
        return !_colon && !_space && _modesAllowed && _modeAllowed;
      }
      if (allowHistoricalEffects && !_separator && !_colon && !_space) {
        // Known historical queries do not mutate the display. The restore
        // batcher suppresses their obsolete PTY replies.
        if (byte == 0x6e &&
            _digits &&
            (_value == 6 || (!_private && _value == 5))) {
          return true;
        }
        if (byte == 0x63 && !_private && _value == 0) return true;
        if (byte == 0x75 && _private && !_digits) return true;
      }
      if (_private) return false;
      if (_space) {
        // DECSCUSR: set cursor shape, not a DCS/keyboard query.
        return byte == 0x71 && !_separator && !_colon && _value <= 6;
      }
      return _plainFinals.contains(byte) && (!_colon || byte == 0x6d);
    }
    if (++_parameterBytes > 128 || _space) return false;
    if (byte == 0x3f && _parameterBytes == 1) {
      _private = true;
      return true;
    }
    if (byte >= 0x30 && byte <= 0x39) {
      _digits = true;
      _value = _value * 10 + byte - 0x30;
      return _value <= 65535;
    }
    if (byte == 0x3b || byte == 0x3a) {
      _separator = true;
      if (byte == 0x3a) _colon = true;
      _modesAllowed = _modesAllowed && _modeAllowed;
      _digits = false;
      _value = 0;
      return true;
    }
    if (byte == 0x20) {
      _space = true;
      return true;
    }
    return false;
  }
}

enum _ScanState {
  ground,
  utf8,
  escape,
  charset,
  csi,
  titleKind,
  titleSeparator,
  title,
  titleEnd,
}
