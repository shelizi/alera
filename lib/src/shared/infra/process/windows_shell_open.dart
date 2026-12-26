import 'dart:ffi' as ffi;
import 'dart:isolate';

import 'package:ffi/ffi.dart';

// coverage:ignore-start
// Windows FFI binding cannot be exercised on non-Windows CI.

/// Opens [path] with the program Windows registered for it. The path is one
/// argument, so `%`, `&`, `^` and `#` in a name are ordinary text, unlike in a
/// command line or a `file:` URL. A network path can block, hence the isolate.
Future<bool> openPathWithWindowsShell(String path) =>
    Isolate.run(() => _shellOpen(path));

bool _shellOpen(String path) {
  final ole32 = ffi.DynamicLibrary.open('ole32.dll');
  final initialize = ole32
      .lookupFunction<
        ffi.Int32 Function(ffi.Pointer<ffi.Void>, ffi.Uint32),
        int Function(ffi.Pointer<ffi.Void>, int)
      >('CoInitializeEx');
  final uninitialize = ole32
      .lookupFunction<ffi.Void Function(), void Function()>('CoUninitialize');
  final execute = ffi.DynamicLibrary.open('shell32.dll')
      .lookupFunction<_ShellExecuteNative, _ShellExecuteDart>('ShellExecuteW');
  // Some shell extensions need COM: apartment threaded, without OLE1 DDE.
  final initialized = initialize(ffi.nullptr, 0x2 | 0x4) >= 0;
  try {
    return using((arena) {
      final status = execute(
        0,
        'open'.toNativeUtf16(allocator: arena),
        path.toNativeUtf16(allocator: arena),
        ffi.nullptr,
        ffi.nullptr,
        1,
      );
      return status > 32;
    });
  } finally {
    if (initialized) {
      uninitialize();
    }
  }
}

typedef _ShellExecuteNative = ffi.IntPtr Function(
  ffi.IntPtr window,
  ffi.Pointer<Utf16> operation,
  ffi.Pointer<Utf16> file,
  ffi.Pointer<Utf16> parameters,
  ffi.Pointer<Utf16> directory,
  ffi.Int32 show,
);
typedef _ShellExecuteDart = int Function(
  int window,
  ffi.Pointer<Utf16> operation,
  ffi.Pointer<Utf16> file,
  ffi.Pointer<Utf16> parameters,
  ffi.Pointer<Utf16> directory,
  int show,
);
// coverage:ignore-end
