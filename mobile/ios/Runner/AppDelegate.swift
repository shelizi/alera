import Flutter
import Network
import Speech
import UIKit
import UserNotifications

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  private let workspaceFileHandoff = WorkspaceFileHandoff()
  private let networkPathMonitor = NetworkPathMonitor()
  private let clipboardPictures = ClipboardPictures()
  private let backgroundGrace = BackgroundGrace()
  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    backgroundGrace.start()
    // Without it iOS shows no notification of an open app and reports no tap.
    UNUserNotificationCenter.current().delegate = self as? UNUserNotificationCenterDelegate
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
    if let clipboardRegistrar = engineBridge.pluginRegistry.registrar(forPlugin: "AleraClipboardPictures") {
      clipboardPictures.register(messenger: clipboardRegistrar.messenger())
    }
    if let deviceRegistrar = engineBridge.pluginRegistry.registrar(forPlugin: "AleraDeviceInfo") {
      let deviceChannel = FlutterMethodChannel(
        name: "dev.leynier.alera/device_info",
        binaryMessenger: deviceRegistrar.messenger()
      )
      deviceChannel.setMethodCallHandler { call, result in
        guard call.method == "getDeviceModel" else {
          result(FlutterMethodNotImplemented)
          return
        }
        var systemInfo = utsname()
        uname(&systemInfo)
        let machine = withUnsafePointer(to: &systemInfo.machine) {
          $0.withMemoryRebound(to: CChar.self, capacity: 1) {
            String(cString: $0)
          }
        }.trimmingCharacters(in: .whitespacesAndNewlines)
        result(machine.isEmpty ? UIDevice.current.model : machine)
      }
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


/// Keeps the app running for a short time after it leaves the screen. iOS
/// otherwise freezes it within seconds, which cuts the Host connection and any
/// upload while the user only looks at another app.
private final class BackgroundGrace: NSObject {
  /// Below the about 30 seconds iOS allows, so the end is never forced.
  private static let duration: TimeInterval = 25
  private var task = UIBackgroundTaskIdentifier.invalid
  private var timer: Timer?

  func start() {
    let center = NotificationCenter.default
    center.addObserver(
      self, selector: #selector(begin),
      name: UIApplication.didEnterBackgroundNotification, object: nil
    )
    center.addObserver(
      self, selector: #selector(end),
      name: UIApplication.willEnterForegroundNotification, object: nil
    )
  }

  @objc private func begin() {
    end()
    task = UIApplication.shared.beginBackgroundTask(withName: "alera-host-connection") { [weak self] in
      self?.end()
    }
    guard task != .invalid else { return }
    timer = Timer.scheduledTimer(withTimeInterval: Self.duration, repeats: false) { [weak self] _ in
      self?.end()
    }
  }

  @objc private func end() {
    timer?.invalidate()
    timer = nil
    guard task != .invalid else { return }
    let finished = task
    task = .invalid
    UIApplication.shared.endBackgroundTask(finished)
  }
}

/// A single advisory default-path stream. No network identifiers leave native code.
private final class NetworkPathMonitor: NSObject, FlutterStreamHandler {
  private struct Route: Equatable {
    let available: Bool
    let interface: NWInterface?
    let transports: [Bool]
    let gateways: [NWEndpoint]

    init(_ path: NWPath) {
      available = path.status != .unsatisfied
      interface = path.availableInterfaces.first
      transports = [.wifi, .cellular, .wiredEthernet, .other].map { path.usesInterfaceType($0) }
      gateways = path.gateways
    }
  }

  private var channel: FlutterEventChannel?
  private var monitor: NWPathMonitor?
  private var route: Route?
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
      let route = Route(path)
      DispatchQueue.main.async {
        guard let self = self, let next = next, self.monitor === next else { return }
        let previous = self.route
        self.route = route
        // The first path is the baseline. iOS also reports changes that leave
        // the route intact, which must not look like a handover.
        guard let previous = previous, previous != route else { return }
        events(route.available)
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
    route = nil
    previous?.pathUpdateHandler = nil
    previous?.cancel()
  }
}

/// A picture on the clipboard. Only "read" touches the content, because iOS
/// asks or tells the user about every app that does.
private final class ClipboardPictures {
  private static let types = [
    ("public.png", "image/png"),
    ("public.jpeg", "image/jpeg"),
    ("com.compuserve.gif", "image/gif"),
    ("org.webmproject.webp", "image/webp"),
  ]

  func register(messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(
      name: "dev.leynier.alera/clipboard_picture",
      binaryMessenger: messenger
    )
    channel.setMethodCallHandler { [weak self] call, result in
      switch call.method {
      case "has":
        result(UIPasteboard.general.hasImages)
      case "read":
        let arguments = call.arguments as? [String: Any]
        let maxBytes = arguments?["maxBytes"] as? Int ?? 10 * 1024 * 1024
        guard let self = self else {
          result(FlutterError(code: "unavailable", message: "The clipboard is unavailable.", details: nil))
          return
        }
        self.read(maxBytes: maxBytes, result: result)
      default:
        result(FlutterMethodNotImplemented)
      }
    }
  }

  private func picture() -> (Data, String)? {
    let pasteboard = UIPasteboard.general
    for (type, mimeType) in Self.types {
      if let data = pasteboard.data(forPasteboardType: type) { return (data, mimeType) }
    }
    // Other kinds, such as HEIC or TIFF, become what an Agent can look at.
    guard let data = pasteboard.image?.pngData() else { return nil }
    return (data, "image/png")
  }

  private func read(maxBytes: Int, result: @escaping FlutterResult) {
    guard let (data, mimeType) = picture() else {
      result(FlutterError(code: "unavailable", message: "The clipboard holds no picture.", details: nil))
      return
    }
    guard data.count <= maxBytes else {
      result(FlutterError(code: "too_large", message: "The picture is too large.", details: nil))
      return
    }
    DispatchQueue.global(qos: .userInitiated).async {
      let manager = FileManager.default
      let directory = manager.temporaryDirectory
        .appendingPathComponent("alera-pasted-pictures", isDirectory: true)
      let file = directory.appendingPathComponent(UUID().uuidString)
      do {
        try manager.createDirectory(at: directory, withIntermediateDirectories: true)
        self.removeOld(in: directory)
        try data.write(to: file, options: .atomic)
        DispatchQueue.main.async { result(["path": file.path, "mimeType": mimeType]) }
      } catch {
        DispatchQueue.main.async {
          result(FlutterError(code: "unreadable", message: "The picture could not be read.", details: nil))
        }
      }
    }
  }

  /// The app removes each one after reading it, unless it was ended before.
  private func removeOld(in directory: URL) {
    let manager = FileManager.default
    let files = (try? manager.contentsOfDirectory(
      at: directory, includingPropertiesForKeys: [.contentModificationDateKey]
    )) ?? []
    for file in files {
      let values = try? file.resourceValues(forKeys: [.contentModificationDateKey])
      if let date = values?.contentModificationDate, date < Date(timeIntervalSinceNow: -3600) {
        try? manager.removeItem(at: file)
      }
    }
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
