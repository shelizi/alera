#include "win32_document_preview.h"

#include <flutter/standard_method_codec.h>
#include <multi_view_desktop/multi_view_desktop.h>
#include <limits>
#include <optional>

namespace {
constexpr UINT_PTR kPreviewSweepTimer = 0xA1E8;
using Value = flutter::EncodableValue;
using Map = flutter::EncodableMap;

const Value* Find(const Map& map, const char* key) {
  const auto it = map.find(Value(key));
  return it == map.end() ? nullptr : &it->second;
}
std::optional<int64_t> Number(const Map& map, const char* key) {
  const auto* value = Find(map, key);
  if (!value) return std::nullopt;
  if (auto* n = std::get_if<int64_t>(value)) return *n;
  if (auto* n = std::get_if<int32_t>(value)) return *n;
  return std::nullopt;
}
std::optional<std::wstring> Path(const Map& map, const char* key) {
  const auto* value = Find(map, key);
  const auto* text = value ? std::get_if<std::string>(value) : nullptr;
  if (!text || text->empty() || text->size() > 131068 ||
      text->find('\0') != std::string::npos) return std::nullopt;
  const int length = static_cast<int>(text->size());
  const int size = ::MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS,
      text->data(), length, nullptr, 0);
  if (size <= 0 || size > 32767) return std::nullopt;
  std::wstring wide(size, L'\0');
  if (::MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS,
      text->data(), length, wide.data(), size) != size) return std::nullopt;
  return wide;
}
bool Rect(const Map& map, RECT& rect) {
  const auto l = Number(map, "left"), t = Number(map, "top");
  const auto r = Number(map, "right"), b = Number(map, "bottom");
  constexpr auto max = std::numeric_limits<LONG>::max();
  if (!l || !t || !r || !b || *l < 0 || *t < 0 || *r <= *l ||
      *b <= *t || *r > max || *b > max) return false;
  rect = {static_cast<LONG>(*l), static_cast<LONG>(*t),
          static_cast<LONG>(*r), static_cast<LONG>(*b)};
  return true;
}
// Resolve only beside the trusted installed executable, never from PATH or
// the currently opened workspace.
std::wstring InstallDirectory() {
  std::wstring path(32768, L'\0');
  const DWORD n = ::GetModuleFileNameW(nullptr, path.data(),
                                      static_cast<DWORD>(path.size()));
  if (!n || n >= path.size()) return {};
  path.resize(n);
  const auto slash = path.find_last_of(L"\\/");
  return slash == std::wstring::npos ? L"" :
      path.substr(0, slash + 1) + L"resources\\alera-preview\\";
}
}  // namespace

void Win32DocumentPreview::Attach(HWND window, HWND flutter_view,
                                  bool shared_engine,
                                  flutter::BinaryMessenger* messenger) {
  window_ = window;
  flutter_view_ = flutter_view;
  shared_engine_ = shared_engine;
  channel_ = std::make_unique<flutter::MethodChannel<Value>>(
      messenger, "dev.leynier.alera/native_document_preview",
      &flutter::StandardMethodCodec::GetInstance());
  channel_->SetMethodCallHandler([this](const auto& call, auto result) {
    HandleCall(call, std::move(result));
  });
}

bool Win32DocumentPreview::Load() {
  if (attempted_) return open_ != nullptr;
  attempted_ = true;
  const auto directory = InstallDirectory();
  if (directory.empty()) return false;
  helper_ = directory + L"alera-native-preview-worker.exe";
  const DWORD attrs = ::GetFileAttributesW(helper_.c_str());
  if (attrs == INVALID_FILE_ATTRIBUTES || (attrs & FILE_ATTRIBUTE_DIRECTORY)) {
    return false;
  }
  const auto dll = directory + L"alera_native_preview.dll";
  module_ = ::LoadLibraryExW(dll.c_str(), nullptr,
      LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
  if (!module_) return false;
  // FARPROC casts are required for a versioned runtime-loaded C ABI.
#pragma warning(push)
#pragma warning(disable : 4191)
  auto version = reinterpret_cast<uint32_t (*)()>(
      ::GetProcAddress(module_, "alera_preview_abi_version"));
  auto open = reinterpret_cast<OpenFn>(
      ::GetProcAddress(module_, "alera_preview_open"));
  auto update = reinterpret_cast<UpdateFn>(
      ::GetProcAddress(module_, "alera_preview_update"));
  auto failure = reinterpret_cast<FailureFn>(
      ::GetProcAddress(module_, "alera_preview_failure_reason"));
  auto search_start = reinterpret_cast<SearchStartFn>(
      ::GetProcAddress(module_, "alera_preview_search_start"));
  auto search_poll = reinterpret_cast<SearchPollFn>(
      ::GetProcAddress(module_, "alera_preview_search_poll"));
  auto search_cancel = reinterpret_cast<CloseFn>(
      ::GetProcAddress(module_, "alera_preview_search_cancel"));
  auto navigate = reinterpret_cast<NavigateFn>(
      ::GetProcAddress(module_, "alera_preview_navigate"));
  auto navigation_status = reinterpret_cast<FailureFn>(
      ::GetProcAddress(module_, "alera_preview_navigation_status"));
  auto navigation_cancel = reinterpret_cast<CloseFn>(
      ::GetProcAddress(module_, "alera_preview_navigation_cancel"));
  auto close = reinterpret_cast<CloseFn>(
      ::GetProcAddress(module_, "alera_preview_close"));
  auto sweep = reinterpret_cast<SweepFn>(
      ::GetProcAddress(module_, "alera_preview_sweep"));
  auto close_all = reinterpret_cast<SweepFn>(
      ::GetProcAddress(module_, "alera_preview_close_all"));
#pragma warning(pop)
  if (!version || version() != 1 || !open || !update || !close ||
      !sweep || !close_all) return false;
  if (!::SetTimer(window_, kPreviewSweepTimer, 250, nullptr)) return false;
  open_ = open;
  update_ = update;
  failure_ = failure;  // Optional for an older ABI v1 preview DLL.
  search_start_ = search_start;
  search_poll_ = search_poll;
  search_cancel_ = search_cancel;
  navigate_ = navigate;
  navigation_status_ = navigation_status;
  navigation_cancel_ = navigation_cancel;
  close_ = close;
  sweep_ = sweep;
  close_all_ = close_all;
  return true;
}

HWND Win32DocumentPreview::ResolveView(int64_t view_id) const {
  const HWND view = shared_engine_
      ? MultiViewDesktopGetFlutterHwnd(view_id)
      : (view_id == 0 ? flutter_view_ : nullptr);
  DWORD pid = 0;
  if (!view || !::IsWindow(view) ||
      ::GetWindowThreadProcessId(view, &pid) != ::GetCurrentThreadId() ||
      pid != ::GetCurrentProcessId()) return nullptr;
  return view;
}

void Win32DocumentPreview::HandleCall(
    const flutter::MethodCall<Value>& call,
    std::unique_ptr<flutter::MethodResult<Value>> result) {
  const auto* args = std::get_if<Map>(call.arguments());
  const auto& method = call.method_name();
  if (method == "navigate" || method == "navigationStatus" ||
      method == "navigationCancel") {
    const auto id = args ? Number(*args, "id") : std::nullopt;
    if (!id || *id <= 0 || !navigate_ || !navigation_status_ ||
        !navigation_cancel_) {
      result->Success(Value(int32_t{3}));
      return;
    }
    const auto token = static_cast<uint64_t>(*id);
    if (method == "navigationCancel") {
      navigation_cancel_(token);
      result->Success();
      return;
    }
    if (method == "navigationStatus") {
      result->Success(Value(navigation_status_(token)));
      return;
    }
    const auto* value = Find(*args, "request");
    const auto* request = value ? std::get_if<std::string>(value) : nullptr;
    if (!request || request->empty() || request->size() > 4096) {
      result->Success(Value(int32_t{3}));
      return;
    }
    result->Success(Value(navigate_(token,
        reinterpret_cast<const uint8_t*>(request->data()), request->size())));
    return;
  }
  if (method == "searchStart") {
    const auto root = args ? Path(*args, "root") : std::nullopt;
    const auto path = args ? Path(*args, "path") : std::nullopt;
    const auto* value = args ? Find(*args, "request") : nullptr;
    const auto* request = value ? std::get_if<std::string>(value) : nullptr;
    if (!root || !path || !request || request->empty() ||
        request->size() > 4096 || !Load() || !search_start_ ||
        !search_poll_ || !search_cancel_) {
      result->Success(Value(int64_t{0}));
      return;
    }
    const auto id = search_start_(helper_.data(), helper_.size(),
        root->data(), root->size(), path->data(), path->size(),
        reinterpret_cast<const uint8_t*>(request->data()), request->size());
    result->Success(Value(static_cast<int64_t>(id)));
    return;
  }
  if (method == "searchPoll" || method == "searchCancel") {
    const auto id = args ? Number(*args, "id") : std::nullopt;
    if (!id || *id <= 0 || !search_poll_ || !search_cancel_) {
      result->Error("search_unavailable");
      return;
    }
    const auto token = static_cast<uint64_t>(*id);
    if (method == "searchCancel") {
      search_cancel_(token);
      result->Success();
      return;
    }
    const auto length = search_poll_(token, nullptr, 0);
    if (length == 0) { result->Success(); return; }
    if (length < 0 || length > 2 * 1024 * 1024) {
      search_cancel_(token);
      result->Error("search_unavailable");
      return;
    }
    std::string reply(static_cast<size_t>(length), '\0');
    if (search_poll_(token, reinterpret_cast<uint8_t*>(reply.data()),
                     reply.size()) != length) {
      search_cancel_(token);
      result->Error("search_unavailable");
      return;
    }
    result->Success(Value(reply));
    return;
  }
  if (method == "open") {
    RECT rect{};
    const auto root = args ? Path(*args, "root") : std::nullopt;
    const auto path = args ? Path(*args, "path") : std::nullopt;
    const auto view_id = args ? Number(*args, "viewId") : std::nullopt;
    if (!args || !root || !path || !view_id || !Rect(*args, rect)) {
      result->Success(Value(int64_t{0}));
      return;
    }
    HWND view = ResolveView(*view_id);
    if (!view || !Load()) {
      result->Success(Value(int64_t{0}));
      return;
    }
    const auto id = open_(reinterpret_cast<uintptr_t>(view),
        helper_.data(), helper_.size(), root->data(), root->size(),
        path->data(), path->size(), rect.left, rect.top, rect.right, rect.bottom);
    result->Success(Value(static_cast<int64_t>(id)));
    return;
  }
  if (method == "update" || method == "close") {
    const auto id = args ? Number(*args, "id") : std::nullopt;
    if (!id || *id <= 0 || !open_) {
      result->Success(Value(int32_t{-1}));
      return;
    }
    if (method == "close") {
      close_(static_cast<uint64_t>(*id));
      result->Success();
      return;
    }
    RECT rect{};
    const auto* visible_value = Find(*args, "visible");
    const auto* visible = visible_value ? std::get_if<bool>(visible_value) : nullptr;
    const bool show = visible && *visible && Rect(*args, rect);
    const auto token = static_cast<uint64_t>(*id);
    auto status = update_(token, rect.left, rect.top, rect.right, rect.bottom,
                          show ? 1 : 0);
    if (status < 0 && failure_) status = failure_(token);
    result->Success(Value(status));
    return;
  }
  result->NotImplemented();
}

bool Win32DocumentPreview::HandleMessage(UINT message, WPARAM wparam) {
  if (message == WM_TIMER && wparam == kPreviewSweepTimer && sweep_) {
    sweep_();
    return true;
  }
  return false;
}

void Win32DocumentPreview::Destroy() {
  if (channel_) channel_->SetMethodCallHandler(nullptr);
  channel_.reset();
  if (close_all_) close_all_();
  if (window_) ::KillTimer(window_, kPreviewSweepTimer);
  window_ = nullptr;
  // Do not FreeLibrary: outstanding supervisor cancellation may still execute.
}
