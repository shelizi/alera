#ifndef RUNNER_STARTUP_TRACE_H_
#define RUNNER_STARTUP_TRACE_H_

#include <windows.h>
#include <cstdio>
#include <cwchar>

// Opt-in native markers use a separate per-process file. No Flutter engine,
// platform channel, arguments, credentials or application logger are needed.
inline void TraceClassicStartup(const char* stage) noexcept {
  wchar_t enabled[2] = {};
  if (::GetEnvironmentVariableW(L"ALERA_STARTUP_TRACE", enabled, 2) != 1 ||
      enabled[0] != L'1') {
    return;
  }
  wchar_t temp[MAX_PATH + 1] = {};
  const DWORD length = ::GetTempPathW(_countof(temp), temp);
  if (length == 0 || length >= _countof(temp)) return;
  wchar_t path[MAX_PATH + 80] = {};
  if (swprintf_s(path, _countof(path), L"%lsalera-startup-%lu-native.log",
                 temp, static_cast<unsigned long>(::GetCurrentProcessId())) < 0) {
    return;
  }
  HANDLE file = ::CreateFileW(
      path, FILE_APPEND_DATA,
      FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
      nullptr, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
  if (file == INVALID_HANDLE_VALUE) return;
  char line[256] = {};
  const int size = sprintf_s(
      line, sizeof(line), "%llu %s\r\n",
      static_cast<unsigned long long>(::GetTickCount64()), stage);
  if (size > 0) {
    DWORD written = 0;
    ::WriteFile(file, line, static_cast<DWORD>(size), &written, nullptr);
    ::FlushFileBuffers(file);
  }
  ::CloseHandle(file);
}

#endif  // RUNNER_STARTUP_TRACE_H_
