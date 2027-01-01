import Flutter
import Foundation

/// iCloud Drive storage for cloud budgets, using the app's ubiquity container.
/// iCloud Drive shows it as "Jolly Budget", so budgets live in
/// iCloud Drive › Jolly Budget › YNAB and can be reached from a Mac in Finder.
///
/// Dart paths are absolute within the container's Documents folder, such as
/// "/YNAB/My Budget~1A2B3C4D.ynab4/Budget.ymeta". All file work runs off the
/// main thread under NSFileCoordinator, as Apple requires for ubiquitous items.
///
/// iCloud has no server-side conditional writes. "add" and "update" uploads
/// are checked against this device's view of the container while a write is
/// coordinated. If two devices still clash, iCloud keeps one version and the
/// sync engine sees the other device's file on its next pull.
final class ICloudStorage {
  static let containerIdentifier = "iCloud.com.jollyant.jollybudget"

  private let queue = DispatchQueue(label: "com.jollyant.jollybudget.icloud", qos: .userInitiated)
  private let files = FileManager.default
  private var documents: URL?

  private enum StorageError: Error {
    case unavailable
    case missing(String)
    case conflict(String)
    case invalid(String)
    case tooLarge(String)
    case timeout(String)

    var flutterError: FlutterError {
      switch self {
      case .unavailable:
        return FlutterError(
          code: "unavailable",
          message: "iCloud Drive is not available. Sign in to iCloud and turn on iCloud Drive for Jolly Budget in Settings.",
          details: nil)
      case .missing(let path):
        return FlutterError(code: "missing", message: "Not found in iCloud Drive: \(path)", details: nil)
      case .conflict(let path):
        return FlutterError(code: "conflict", message: "iCloud Drive refused the change to \(path)", details: nil)
      case .invalid(let detail):
        return FlutterError(code: "invalid", message: "Invalid iCloud Drive request: \(detail)", details: nil)
      case .tooLarge(let path):
        return FlutterError(code: "tooLarge", message: "The iCloud Drive file is too large: \(path)", details: nil)
      case .timeout(let path):
        return FlutterError(code: "timeout", message: "iCloud Drive did not finish downloading \(path). Try again when you are online.", details: nil)
      }
    }
  }

  func register(with messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(name: "com.jollyant.jollybudget/icloud", binaryMessenger: messenger)
    channel.setMethodCallHandler { [weak self] call, result in
      guard let self = self else {
        result(FlutterMethodNotImplemented)
        return
      }
      self.queue.async {
        let reply: Any?
        do {
          reply = try self.handle(call)
        } catch let error as StorageError {
          reply = error.flutterError
        } catch {
          reply = FlutterError(code: "io", message: error.localizedDescription, details: nil)
        }
        DispatchQueue.main.async { result(reply) }
      }
    }
  }

  private func handle(_ call: FlutterMethodCall) throws -> Any? {
    let arguments = call.arguments as? [String: Any] ?? [:]
    func text(_ key: String) throws -> String {
      guard let value = arguments[key] as? String else { throw StorageError.invalid("missing \(key)") }
      return value
    }
    switch call.method {
    case "available":
      do {
        _ = try container()
        return true
      } catch StorageError.unavailable {
        return false
      }
    case "list":
      return try list(text("folder"))
    case "listFolders":
      return try listFolders(text("folder"))
    case "makeFolder":
      try files.createDirectory(at: resolve(text("folder")), withIntermediateDirectories: true)
      return true
    case "download":
      let limit = (arguments["maxBytes"] as? NSNumber)?.intValue ?? 64 * 1024 * 1024
      return try download(text("path"), to: text("destination"), maxBytes: limit)
    case "upload":
      guard let bytes = arguments["bytes"] as? FlutterStandardTypedData else {
        throw StorageError.invalid("missing bytes")
      }
      return try upload(text("path"), data: bytes.data, mode: text("mode"), expected: arguments["rev"] as? String)
    default:
      return FlutterMethodNotImplemented
    }
  }

  private func container() throws -> URL {
    guard files.ubiquityIdentityToken != nil else { throw StorageError.unavailable }
    if let documents = documents { return documents }
    // Can block while iCloud sets up the container; this runs on `queue`.
    guard let root = files.url(forUbiquityContainerIdentifier: ICloudStorage.containerIdentifier) else {
      throw StorageError.unavailable
    }
    let url = root.appendingPathComponent("Documents", isDirectory: true)
    try files.createDirectory(at: url, withIntermediateDirectories: true)
    documents = url
    return url
  }

  /// "/YNAB/x" inside the container. Refuses relative paths and "." or "..".
  private func resolve(_ path: String) throws -> URL {
    guard path.hasPrefix("/"), !path.contains("\0"), !path.contains("\\") else {
      throw StorageError.invalid(path)
    }
    let parts = path.split(separator: "/").map(String.init)
    guard !parts.contains(where: { $0 == "." || $0 == ".." }) else { throw StorageError.invalid(path) }
    let base = try container()
    return parts.reduce(base) { $0.appendingPathComponent($1) }
  }

  /// Older iOS versions keep a not-yet-downloaded file as ".name.icloud".
  private func placeholder(for url: URL) -> URL {
    url.deletingLastPathComponent().appendingPathComponent("." + url.lastPathComponent + ".icloud")
  }

  private func isDirectory(_ url: URL) -> Bool {
    var directory: ObjCBool = false
    return files.fileExists(atPath: url.path, isDirectory: &directory) && directory.boolValue
  }

  /// A revision from the file's content modification time and size. It is
  /// read the same way for listings, downloads and uploads, so it compares.
  private func revision(of url: URL) throws -> (rev: String, size: Int) {
    let values = try URL(fileURLWithPath: url.path).resourceValues(forKeys: [
      .contentModificationDateKey, .fileSizeKey,
    ])
    let modified = values.contentModificationDate?.timeIntervalSince1970 ?? 0
    let size = values.fileSize ?? 0
    return (String(format: "%.6f-%d", modified, size), size)
  }

  private func list(_ folder: String) throws -> [[String: Any]] {
    let root = try resolve(folder)
    guard isDirectory(root) else { throw StorageError.missing(folder) }
    var entries: [[String: Any]] = []
    func visit(_ directory: URL, _ prefix: String, _ depth: Int) throws {
      guard depth < 24 else { throw StorageError.invalid("\(folder) is nested too deeply") }
      for child in try files.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil) {
        let name = child.lastPathComponent
        if isDirectory(child) {
          try visit(child, prefix + name + "/", depth + 1)
        } else if name.hasPrefix(".") && name.hasSuffix(".icloud") {
          let real = String(name.dropFirst().dropLast(".icloud".count))
          if real.isEmpty || real.hasPrefix(".") { continue }
          let info = NSDictionary(contentsOf: child)
          let size = (info?["NSURLFileSizeKey"] as? NSNumber)?.intValue ?? 0
          // Never equal to a downloaded file's revision, so a file that was
          // evicted from this device is fetched again when it is needed.
          entries.append(["path": prefix + real, "rev": "placeholder-\(size)", "size": size])
        } else if !name.hasPrefix(".") {
          let (rev, size) = try revision(of: child)
          entries.append(["path": prefix + name, "rev": rev, "size": size])
        }
      }
    }
    try visit(root, "", 0)
    return entries
  }

  private func listFolders(_ folder: String) throws -> [String] {
    let root = try resolve(folder)
    guard isDirectory(root) else { return [] }
    let base = folder.hasSuffix("/") ? String(folder.dropLast()) : folder
    return try files.contentsOfDirectory(at: root, includingPropertiesForKeys: nil)
      .filter { isDirectory($0) && !$0.lastPathComponent.hasPrefix(".") }
      .map { base + "/" + $0.lastPathComponent }
      .sorted()
  }

  /// Asks iCloud for the file and waits for it. Accepts an older local copy
  /// after ten seconds, so the app keeps working offline.
  private func waitUntilDownloaded(_ url: URL, _ path: String) throws {
    guard files.fileExists(atPath: url.path) || files.fileExists(atPath: placeholder(for: url).path) else {
      throw StorageError.missing(path)
    }
    try? files.startDownloadingUbiquitousItem(at: url)
    let started = Date()
    while true {
      let values = try? URL(fileURLWithPath: url.path).resourceValues(forKeys: [
        .ubiquitousItemDownloadingStatusKey, .ubiquitousItemDownloadingErrorKey,
      ])
      if let error = values?.ubiquitousItemDownloadingError { throw error }
      let waited = Date().timeIntervalSince(started)
      if files.fileExists(atPath: url.path) {
        let status = values?.ubiquitousItemDownloadingStatus
        if status == nil || status == .current { return }
        if status == .downloaded && waited > 10 { return }
      }
      if waited > 120 { throw StorageError.timeout(path) }
      Thread.sleep(forTimeInterval: 0.25)
    }
  }

  private func download(_ path: String, to destination: String, maxBytes: Int) throws -> String {
    let url = try resolve(path)
    try waitUntilDownloaded(url, path)
    let target = URL(fileURLWithPath: destination)
    var coordinationError: NSError?
    var outcome: Result<String, Error> = .failure(StorageError.missing(path))
    NSFileCoordinator(filePresenter: nil).coordinate(
      readingItemAt: url, options: [], error: &coordinationError
    ) { readURL in
      do {
        let (rev, size) = try self.revision(of: readURL)
        guard size <= maxBytes else { throw StorageError.tooLarge(path) }
        if self.files.fileExists(atPath: target.path) { try self.files.removeItem(at: target) }
        try self.files.copyItem(at: readURL, to: target)
        outcome = .success(rev)
      } catch {
        outcome = .failure(error)
      }
    }
    if let error = coordinationError { throw error }
    return try outcome.get()
  }

  private func upload(_ path: String, data: Data, mode: String, expected: String?) throws -> String {
    guard mode == "add" || mode == "update" else { throw StorageError.invalid("mode \(mode)") }
    let url = try resolve(path)
    try files.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    if mode == "update" {
      do {
        try waitUntilDownloaded(url, path)
      } catch StorageError.missing(_) {
        throw StorageError.conflict(path)
      }
    }
    var coordinationError: NSError?
    var outcome: Result<String, Error> = .failure(StorageError.conflict(path))
    NSFileCoordinator(filePresenter: nil).coordinate(
      writingItemAt: url, options: .forReplacing, error: &coordinationError
    ) { writeURL in
      do {
        let exists = self.files.fileExists(atPath: writeURL.path)
          || self.files.fileExists(atPath: self.placeholder(for: writeURL).path)
        if mode == "add" && exists { throw StorageError.conflict(path) }
        if mode == "update" {
          guard exists, let expected = expected else { throw StorageError.conflict(path) }
          let current = try self.revision(of: writeURL).rev
          guard current == expected else { throw StorageError.conflict(path) }
        }
        try data.write(to: writeURL, options: .atomic)
        outcome = .success(try self.revision(of: writeURL).rev)
      } catch {
        outcome = .failure(error)
      }
    }
    if let error = coordinationError { throw error }
    return try outcome.get()
  }
}
