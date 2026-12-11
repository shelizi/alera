import Flutter
import Network
import Speech
import UIKit

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  private let workspaceFileHandoff = WorkspaceFileHandoff()
  private let networkPathMonitor = NetworkPathMonitor()
  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    if let networkRegistrar = engineBridge.pluginRegistry.registrar(forPlugin: "AleraNetworkPath") {
      networkPathMonitor.register(messenger: networkRegistrar.messenger())
    }
    if let fileRegistrar = engineBridge.pluginRegistry.registrar(forPlugin: "AleraWorkspaceFileHandoff") {
      workspaceFileHandoff.register(messenger: fileRegistrar.messenger())
    }
    guard let registrar = engineBridge.pluginRegistry.registrar(
      forPlugin: "AleraSpeechCapabilities"
    ) else {
      return
    }
    let channel = FlutterMethodChannel(
      name: "dev.leynier.alera/speech_capabilities",
      binaryMessenger: registrar.messenger()
    )
    channel.setMethodCallHandler { call, result in
      guard call.method == "supportsOnDevice" else {
        result(FlutterMethodNotImplemented)
        return
      }
      let arguments = call.arguments as? [String: Any]
      let localeId = arguments?["localeId"] as? String
      let locale = localeId.map { Locale(identifier: $0) } ?? Locale.current
      result(SFSpeechRecognizer(locale: locale)?.supportsOnDeviceRecognition == true)
    }
  }
}


/// A single advisory default-path stream. No network identifiers leave native code.
private final class NetworkPathMonitor: NSObject, FlutterStreamHandler {
  private var channel: FlutterEventChannel?
  private var monitor: NWPathMonitor?
  private var receivedBaseline = false
  private let queue = DispatchQueue(label: "dev.leynier.alera.network-path")

  func register(messenger: FlutterBinaryMessenger) {
    stop()
    channel?.setStreamHandler(nil)
    let next = FlutterEventChannel(
      name: "dev.leynier.alera/network_path",
      binaryMessenger: messenger
    )
    next.setStreamHandler(self)
    channel = next
  }

  func onListen(withArguments arguments: Any?, eventSink events: @escaping FlutterEventSink) -> FlutterError? {
    stop()
    let next = NWPathMonitor()
    monitor = next
    next.pathUpdateHandler = { [weak self, weak next] path in
      let available = path.status != .unsatisfied
      DispatchQueue.main.async {
        guard let self = self, let next = next, self.monitor === next else { return }
        if !self.receivedBaseline {
          self.receivedBaseline = true
          return
        }
        events(available)
      }
    }
    next.start(queue: queue)
    return nil
  }

  func onCancel(withArguments arguments: Any?) -> FlutterError? {
    stop()
    return nil
  }

  private func stop() {
    let previous = monitor
    monitor = nil
    receivedBaseline = false
    previous?.pathUpdateHandler = nil
    previous?.cancel()
  }
}

/// Native Files export and Open In menu for completed app-private downloads.
/// The receiving app can read the retained local file after the menu closes.
private final class WorkspaceFileHandoff: NSObject, UIDocumentPickerDelegate, UIDocumentInteractionControllerDelegate {
  private var saveResult: FlutterResult?
  private var interaction: UIDocumentInteractionController?

  func register(messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(
      name: "dev.leynier.alera/workspace_file_handoff",
      binaryMessenger: messenger
    )
    channel.setMethodCallHandler { [weak self] call, result in
      guard let self = self else {
        result(FlutterError(code: "unavailable", message: "File handoff unavailable.", details: nil))
        return
      }
      self.handle(call, result: result)
    }
  }

  private func scopedFile(_ path: String) -> URL? {
    let manager = FileManager.default
    let file = URL(fileURLWithPath: path).standardizedFileURL.resolvingSymlinksInPath()
    let directory = file.deletingLastPathComponent()
    let root = directory.deletingLastPathComponent().standardizedFileURL
    let bases = manager.urls(for: .cachesDirectory, in: .userDomainMask) + [manager.temporaryDirectory]
    let allowed = bases.contains { base in
      base.appendingPathComponent("alera-workspace-exports", isDirectory: true)
        .standardizedFileURL.resolvingSymlinksInPath().path == root.path
    }
    guard allowed, directory.lastPathComponent.hasPrefix("export-"),
          !file.lastPathComponent.hasPrefix(".alera-mobile-"),
          let values = try? file.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey]),
          values.isRegularFile == true, let size = values.fileSize,
          size >= 0, size <= 256 * 1024 * 1024 else { return nil }
    return file
  }

  private func presenter() -> UIViewController? {
    let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
    guard let window = scenes.filter({ $0.activationState == .foregroundActive })
      .flatMap({ $0.windows }).first(where: { $0.isKeyWindow }),
      var controller = window.rootViewController else { return nil }
    while let next = controller.presentedViewController { controller = next }
    return controller.viewIfLoaded?.window == nil ? nil : controller
  }

  private func handle(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
    guard call.method == "save" || call.method == "open" else {
      result(FlutterMethodNotImplemented)
      return
    }
    guard saveResult == nil, interaction == nil else {
      result(FlutterError(code: "busy", message: "A file action is already active.", details: nil))
      return
    }
    guard let args = call.arguments as? [String: Any], let path = args["path"] as? String,
          let file = scopedFile(path) else {
      result(FlutterError(code: "invalid_export", message: "A complete private export is required.", details: nil))
      return
    }
    guard let controller = presenter() else {
      result("unavailable")
      return
    }
    if call.method == "save" {
      let picker: UIDocumentPickerViewController
      if #available(iOS 14.0, *) {
        picker = UIDocumentPickerViewController(forExporting: [file], asCopy: true)
      } else {
        picker = UIDocumentPickerViewController(url: file, in: .exportToService)
      }
      picker.delegate = self
      saveResult = result
      controller.present(picker, animated: true)
    } else {
      let menu = UIDocumentInteractionController(url: file)
      menu.delegate = self
      interaction = menu
      let bounds = controller.view.bounds
      let anchor = CGRect(x: bounds.midX, y: bounds.midY, width: 1, height: 1)
      let presented = menu.presentOpenInMenu(from: anchor, in: controller.view, animated: true)
      if !presented { interaction = nil }
      result(presented ? "presented" : "unavailable")
    }
  }

  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    let result = saveResult
    saveResult = nil
    result?(urls.isEmpty ? "cancelled" : "saved")
  }

  func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
    let result = saveResult
    saveResult = nil
    result?("cancelled")
  }

  func documentInteractionControllerDidDismissOpenInMenu(_ controller: UIDocumentInteractionController) {
    if interaction === controller { interaction = nil }
  }
}
