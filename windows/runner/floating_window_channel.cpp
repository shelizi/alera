#include "floating_window_channel.h"

#include <flutter/standard_method_codec.h>
#include <multi_view_desktop/multi_view_desktop.h>

#include <optional>
#include <string>
#include <utility>

#include "utils.h"

namespace {

using flutter::EncodableList;
using flutter::EncodableMap;
using flutter::EncodableValue;

std::optional<int64_t> Number(const EncodableMap* values, const char* name) {
  if (values == nullptr) return std::nullopt;
  const auto found = values->find(EncodableValue(name));
  if (found == values->end()) return std::nullopt;
  if (const auto* narrow = std::get_if<int32_t>(&found->second)) return *narrow;
  if (const auto* wide = std::get_if<int64_t>(&found->second)) return *wide;
  return std::nullopt;
}

bool Flag(const EncodableMap* values, const char* name) {
  if (values == nullptr) return false;
  const auto found = values->find(EncodableValue(name));
  if (found == values->end()) return false;
  const auto* flag = std::get_if<bool>(&found->second);
  return flag != nullptr && *flag;
}

}  // namespace

void FloatingWindowChannel::Attach(HWND main_window,
                                   flutter::BinaryMessenger* messenger) {
  main_window_ = main_window;
  channel_ = std::make_shared<flutter::MethodChannel<EncodableValue>>(
      messenger, "dev.leynier.alera/floating_window",
      &flutter::StandardMethodCodec::GetInstance());
  channel_->SetMethodCallHandler(
      [this](const auto& call, auto result) { Handle(call, std::move(result)); });
}

void FloatingWindowChannel::Destroy() {
  shortcut_.Release();
  channel_.reset();
}

bool FloatingWindowChannel::HandleMessage(UINT message, WPARAM wparam) {
  // Sent to every window of the program, whichever of them is activated.
  if (message == WM_ACTIVATEAPP) shortcut_.SetInFront(wparam != FALSE);
  if (!shortcut_.IsPress(message, wparam)) return false;
  if (channel_) {
    channel_->InvokeMethod(
        "shortcutPressed",
        std::make_unique<EncodableValue>(IsOwnWindowInFront()));
  }
  return true;
}

void FloatingWindowChannel::Handle(
    const flutter::MethodCall<EncodableValue>& call,
    std::unique_ptr<flutter::MethodResult<EncodableValue>> result) {
  const std::string& method = call.method_name();
  const auto* values = std::get_if<EncodableMap>(call.arguments());

  if (method == "registerShortcut") {
    const auto key = Number(values, "key");
    const bool held =
        key && shortcut_.Hold(
                   main_window_,
                   static_cast<UINT>(Number(values, "modifiers").value_or(0)),
                   static_cast<UINT>(*key));
    shortcut_.SetInFront(IsOwnWindowInFront());
    result->Success(EncodableValue(held));
    return;
  }
  if (method == "releaseShortcut") {
    shortcut_.Release();
    result->Success();
    return;
  }

  const auto view_id = Number(values, "viewId");
  const HWND view =
      view_id ? MultiViewDesktopGetFlutterHwnd(*view_id) : nullptr;
  if (method == "setKeepOnTop") {
    result->Success(
        EncodableValue(KeepWindowOnTop(view, Flag(values, "value"))));
  } else if (method == "returnKeyboard") {
    ReturnKeyboardFrom(view);
    result->Success();
  } else if (method == "acceptFiles") {
    std::weak_ptr<flutter::MethodChannel<EncodableValue>> weak = channel_;
    result->Success(EncodableValue(AcceptFilesOnView(
        view, [weak, id = view_id.value_or(0)](
                  const std::vector<std::wstring>& paths, POINT point) {
          const auto channel = weak.lock();
          if (!channel) return;
          EncodableList names;
          for (const auto& path : paths) {
            names.emplace_back(Utf8FromUtf16(path.c_str()));
          }
          channel->InvokeMethod(
              "filesDropped",
              std::make_unique<EncodableValue>(EncodableMap{
                  {EncodableValue("viewId"), EncodableValue(id)},
                  {EncodableValue("x"),
                   EncodableValue(static_cast<int32_t>(point.x))},
                  {EncodableValue("y"),
                   EncodableValue(static_cast<int32_t>(point.y))},
                  {EncodableValue("paths"), EncodableValue(names)},
              }));
        })));
  } else {
    result->NotImplemented();
  }
}
