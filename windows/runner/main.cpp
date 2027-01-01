#include <flutter/dart_project.h>
#include <flutter/flutter_view_controller.h>
#include <windows.h>

#include <algorithm>
#include <string>
#include <vector>
#include "flutter_window.h"
#include "shared_engine_startup_mode.h"
#include "startup_trace.h"
#include "utils.h"
#include "win32_dark_mode.h"
#include "win32_single_instance.h"

// A malformed or merely substring-matching flag must never bypass the
// primary Alera single-instance gate.
static bool IsDetachedChildInvocation(const std::vector<std::string>& args) {
  if (args.size() != 3 || args[0] != "--alera-detached-tab") return false;
  const auto& port = args[1];
  if (port.empty() || port.size() > 5 ||
      !std::all_of(port.begin(), port.end(),
                   [](char c) { return c >= '0' && c <= '9'; })) {
    return false;
  }
  const int port_number = std::stoi(port);
  if (port_number < 1 || port_number > 65535) return false;
  const auto& capability = args[2];
  return capability.size() == 40 &&
         std::all_of(capability.begin(), capability.end(), [](char c) {
           return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
         });
}

int APIENTRY wWinMain(_In_ HINSTANCE instance, _In_opt_ HINSTANCE prev,
                      _In_ wchar_t *command_line, _In_ int show_command) {
  TraceClassicStartup("native.main.enter");
  // Restarted by one of Alera's background commands: what was added for that
  // command is no setting of the user, and terminals must not inherit it.
  if (::GetEnvironmentVariableW(L"ALERA_ADDED_NO_CURRENT_DIRECTORY", nullptr,
                                0) != 0) {
    ::SetEnvironmentVariableW(L"NoDefaultCurrentDirectoryInExePath", nullptr);
    ::SetEnvironmentVariableW(L"ALERA_ADDED_NO_CURRENT_DIRECTORY", nullptr);
  }
  // Detached tab children have a one-time loopback capability and must not
  // activate (or replace) the primary Alera window.
  std::vector<std::string> command_line_arguments = GetCommandLineArguments();
  const bool detached_tab = IsDetachedChildInvocation(command_line_arguments);
#if defined(ALERA_MCP_E2E_SECOND_SHELL)
  // The exact flag is accepted only by the isolated test binary.
  const bool mcp_second_shell = command_line_arguments.size() == 1 &&
      command_line_arguments[0] == "--alera-mcp-e2e-second-shell";
#else
  const bool mcp_second_shell = false;
#endif
  // Normal Windows startup now uses one Engine and multiple native Flutter
  // Views by default. Explicit --alera-legacy-detached-tabs (or an unknown
  // invocation) falls back to the proven multi-process window model. Detached
  // child processes *always* own an independent Flutter Engine.
  const bool shared_engine_tabs =
      ShouldUseSharedEngineTabs(command_line_arguments, detached_tab);
  TraceClassicStartup(shared_engine_tabs ? "native.mode.shared" : "native.mode.single");
  Win32SingleInstance single_instance(
      detached_tab ? std::wstring(ALERA_APP_ID) + L".detached." +
                         std::to_wstring(GetCurrentProcessId())
                   : mcp_second_shell
                         ? std::wstring(ALERA_APP_ID) + L".mcp-e2e-second-shell"
                         : std::wstring(ALERA_APP_ID));
  TraceClassicStartup("native.single_instance.begin");
  const auto start = single_instance.Start();
  TraceClassicStartup("native.single_instance.returned");
  if (start == Win32SingleInstance::StartResult::forwarded) {
    return EXIT_SUCCESS;
  }
  if (start == Win32SingleInstance::StartResult::failed) {
    ::MessageBoxW(nullptr, L"Unable to activate the Alera application instance.",
                  ALERA_APP_NAME, MB_OK | MB_ICONERROR);
    return EXIT_FAILURE;
  }

  // Alera is dark-only; must run before any menu or window is created so the
  // OS renders dark popup menus for the whole process.
  EnableAleraDarkMode();

  // Attach to console when present (e.g., 'flutter run') or create a
  // new console when running with a debugger.
  if (!::AttachConsole(ATTACH_PARENT_PROCESS) && ::IsDebuggerPresent()) {
    CreateAndAttachConsole();
  }

  // Initialize COM, so that it is available for use in the library and/or
  // plugins.
  ::CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);

  flutter::DartProject project(L"data");

  // Opt-in renderer comparison for Windows Release, whose embedder ignores
  // FLUTTER_ENGINE_SWITCHES. Leave the engine default unchanged otherwise.
  wchar_t renderer[16] = {};
  const DWORD renderer_length =
      ::GetEnvironmentVariableW(L"ALERA_CLASSIC_RENDERER", renderer,
                                _countof(renderer));
  if (renderer_length > 0 && renderer_length < _countof(renderer)) {
    const std::wstring mode(renderer, renderer_length);
    if (mode == L"skia") {
      project.set_impeller_switch(flutter::ImpellerSwitch::Disabled);
      TraceClassicStartup("native.renderer.skia");
    } else if (mode == L"impeller") {
      project.set_impeller_switch(flutter::ImpellerSwitch::Enabled);
      TraceClassicStartup("native.renderer.impeller");
    }
  }

  project.set_dart_entrypoint_arguments(std::move(command_line_arguments));

  FlutterWindow window(project, shared_engine_tabs);
  Win32Window::Point origin(10, 10);
  Win32Window::Size size(1280, 720);
  if (detached_tab) {
    // A torn-off tab opens near its drop point instead of hiding the primary
    // editor under another 1280px window anchored to (10, 10). Clamp to the
    // nearest monitor's usable region, including negative monitor origins.
    POINT pointer{};
    if (::GetCursorPos(&pointer)) {
      const HMONITOR monitor =
          ::MonitorFromPoint(pointer, MONITOR_DEFAULTTONEAREST);
      MONITORINFO info{sizeof(MONITORINFO)};
      if (::GetMonitorInfoW(monitor, &info)) {
        const int left = static_cast<int>(info.rcWork.left);
        const int top = static_cast<int>(info.rcWork.top);
        const int right = static_cast<int>(info.rcWork.right);
        const int bottom = static_cast<int>(info.rcWork.bottom);
        const int width = std::min(1024, right - left);
        const int height = std::min(720, bottom - top);
        if (width > 0 && height > 0) {
          size = Win32Window::Size(width, height);
          origin = Win32Window::Point(
              std::clamp(static_cast<int>(pointer.x) - 120, left,
                         std::max(left, right - width)),
              std::clamp(static_cast<int>(pointer.y) - 40, top,
                         std::max(top, bottom - height)));
        }
      }
    }
  }
  TraceClassicStartup("native.window.create.begin");
  if (!window.Create(ALERA_APP_NAME, origin, size)) {
    TraceClassicStartup("native.window.create.failed");
    return EXIT_FAILURE;
  }
  TraceClassicStartup("native.window.create.ok");
  window.SetQuitOnClose(true);

  TraceClassicStartup("native.message_loop.enter");
  const int exit_code = single_instance.RunMessageLoop(window.GetHandle());

  ::CoUninitialize();
  return exit_code;
}
