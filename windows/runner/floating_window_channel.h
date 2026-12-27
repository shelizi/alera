#ifndef RUNNER_FLOATING_WINDOW_CHANNEL_H_
#define RUNNER_FLOATING_WINDOW_CHANNEL_H_

#include <flutter/encodable_value.h>
#include <flutter/method_channel.h>

#include <memory>

#include "win32_floating_window.h"

// Lets Dart reach win32_floating_window. Only for the shared engine, because
// the floating window is one of its views.
class FloatingWindowChannel {
 public:
  void Attach(HWND main_window, flutter::BinaryMessenger* messenger);
  void Destroy();
  bool HandleMessage(UINT message, WPARAM wparam);

 private:
  void Handle(
      const flutter::MethodCall<flutter::EncodableValue>& call,
      std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>> result);

  HWND main_window_ = nullptr;
  // Shared so that a drop that comes after Destroy finds nothing.
  std::shared_ptr<flutter::MethodChannel<flutter::EncodableValue>> channel_;
  Win32SystemShortcut shortcut_;
};

#endif  // RUNNER_FLOATING_WINDOW_CHANNEL_H_
