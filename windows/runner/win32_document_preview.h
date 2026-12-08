#ifndef RUNNER_WIN32_DOCUMENT_PREVIEW_H_
#define RUNNER_WIN32_DOCUMENT_PREVIEW_H_

#include <windows.h>
#include <flutter/encodable_value.h>
#include <flutter/method_channel.h>
#include <cstdint>
#include <memory>
#include <string>

// Only the platform thread may call the Rust anchor ABI. The library is
// deliberately retained until process exit, because supervisors outlive
// individual tabs while cancelling COM calls.
class Win32DocumentPreview {
 public:
  void Attach(HWND window, HWND flutter_view, bool shared_engine,
              flutter::BinaryMessenger* messenger);
  void Destroy();
  bool HandleMessage(UINT message, WPARAM wparam);
 private:
  using Value = flutter::EncodableValue;
  using OpenFn = uint64_t (*)(uintptr_t, const wchar_t*, size_t,
      const wchar_t*, size_t, const wchar_t*, size_t,
      int32_t, int32_t, int32_t, int32_t);
  using UpdateFn = int32_t (*)(uint64_t, int32_t, int32_t, int32_t, int32_t, int32_t);
  using FailureFn = int32_t (*)(uint64_t);
  using CloseFn = void (*)(uint64_t);
  using SearchStartFn = uint64_t (*)(const wchar_t*, size_t,
      const wchar_t*, size_t, const wchar_t*, size_t, const uint8_t*, size_t);
  using SearchPollFn = int32_t (*)(uint64_t, uint8_t*, size_t);
  using NavigateFn = int32_t (*)(uint64_t, const uint8_t*, size_t);
  using SweepFn = void (*)();
  bool Load();
  HWND ResolveView(int64_t view_id) const;
  void HandleCall(const flutter::MethodCall<Value>& call,
                  std::unique_ptr<flutter::MethodResult<Value>> result);
  HWND window_ = nullptr;
  HWND flutter_view_ = nullptr;
  bool shared_engine_ = false;
  bool attempted_ = false;
  HMODULE module_ = nullptr;
  std::wstring helper_;
  OpenFn open_ = nullptr;
  UpdateFn update_ = nullptr;
  FailureFn failure_ = nullptr;
  SearchStartFn search_start_ = nullptr;
  SearchPollFn search_poll_ = nullptr;
  CloseFn search_cancel_ = nullptr;
  NavigateFn navigate_ = nullptr;
  FailureFn navigation_status_ = nullptr;
  CloseFn navigation_cancel_ = nullptr;
  CloseFn close_ = nullptr;
  SweepFn sweep_ = nullptr;
  SweepFn close_all_ = nullptr;
  std::unique_ptr<flutter::MethodChannel<Value>> channel_;
};
#endif
