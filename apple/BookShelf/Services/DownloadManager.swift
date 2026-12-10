import Foundation
import ReadiumZIPFoundation
import UIKit

/// Stores book files: explicit downloads (kept) and books loaded on demand (cache, may be purged).
@MainActor
final class DownloadManager: ObservableObject {
  static let shared = DownloadManager()

  /// Running downloads and their progress, by book id.
  @Published private(set) var active: [String: Double] = [:]
  /// Books that are downloaded for offline use.
  @Published private(set) var downloaded: Set<String> = []
  @Published var lastError: String?

  private var tasks: [String: Task<Void, Never>] = [:]
  private let fm = FileManager.default

  let downloadsRoot: URL
  let cacheRoot: URL

  private init() {
    downloadsRoot = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("Downloads", isDirectory: true)
    cacheRoot = fm.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("Books", isDirectory: true)
    try? fm.createDirectory(at: downloadsRoot, withIntermediateDirectories: true)
    try? fm.createDirectory(at: cacheRoot, withIntermediateDirectories: true)
    var excluded = downloadsRoot
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try? excluded.setResourceValues(values)
    scan()
  }

  private func scan() {
    var found: Set<String> = []
    let servers = (try? fm.contentsOfDirectory(at: downloadsRoot, includingPropertiesForKeys: nil)) ?? []
    for server in servers {
      for folder in (try? fm.contentsOfDirectory(at: server, includingPropertiesForKeys: nil)) ?? [] {
        guard fm.fileExists(atPath: folder.appendingPathComponent(".complete").path),
          let id = try? String(contentsOf: folder.appendingPathComponent("id.txt"), encoding: .utf8)
        else { continue }
        found.insert(id)
      }
    }
    downloaded = found
  }

  // MARK: Paths

  private func folder(for book: Book, in root: URL) -> URL {
    let safe = book.remoteID.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? UUID().uuidString
    return root.appendingPathComponent(book.serverID.uuidString, isDirectory: true)
      .appendingPathComponent(String(safe.prefix(120)), isDirectory: true)
  }

  private func storedFile(in folder: URL) -> URL? {
    guard fm.fileExists(atPath: folder.appendingPathComponent(".complete").path) else { return nil }
    let files = (try? fm.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
    return files.first { $0.lastPathComponent.hasPrefix("book.") }
  }

  /// The book file if it is on this device (downloaded or cached).
  func localFile(for book: Book) -> URL? {
    storedFile(in: folder(for: book, in: downloadsRoot)) ?? storedFile(in: folder(for: book, in: cacheRoot))
  }

  func localCover(for book: Book) -> URL? {
    for root in [downloadsRoot, cacheRoot] {
      let url = folder(for: book, in: root).appendingPathComponent("cover.jpg")
      if fm.fileExists(atPath: url.path) { return url }
    }
    return nil
  }

  func isDownloaded(_ book: Book) -> Bool { downloaded.contains(book.id) }

  // MARK: Downloads

  func download(_ book: Book) {
    guard tasks[book.id] == nil, !isDownloaded(book) else { return }
    LibraryStore.shared.add(book)
    active[book.id] = 0
    tasks[book.id] = Task { [weak self] in
      guard let self else { return }
      do {
        let target = self.folder(for: book, in: self.downloadsRoot)
        let cached = self.folder(for: book, in: self.cacheRoot)
        if self.storedFile(in: cached) != nil {
          // Already loaded on demand: move it over.
          try? self.fm.removeItem(at: target)
          try self.fm.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
          try self.fm.moveItem(at: cached, to: target)
        } else {
          try await self.fetch(book, into: target) { [weak self] value in self?.active[book.id] = value }
        }
        self.downloaded.insert(book.id)
      } catch is CancellationError {
      } catch {
        if (error as? URLError)?.code != .cancelled {
          self.lastError = String(localized: "„\(book.title)“ konnte nicht geladen werden: \(error.localizedDescription)")
        }
      }
      self.active[book.id] = nil
      self.tasks[book.id] = nil
    }
  }

  func cancel(_ book: Book) {
    tasks[book.id]?.cancel()
    tasks[book.id] = nil
    active[book.id] = nil
    try? fm.removeItem(at: folder(for: book, in: downloadsRoot))
  }

  func delete(_ book: Book) {
    cancel(book)
    try? fm.removeItem(at: folder(for: book, in: downloadsRoot))
    try? fm.removeItem(at: folder(for: book, in: cacheRoot))
    downloaded.remove(book.id)
  }

  /// Loads a book for reading: uses the downloaded or cached file, or fetches it into the cache.
  func ensureLocal(_ book: Book, progress: @escaping (Double) -> Void) async throws -> URL {
    if let file = localFile(for: book) { return file }
    let target = folder(for: book, in: cacheRoot)
    try await fetch(book, into: target, progress: progress)
    guard let file = storedFile(in: target) else { throw AppError(String(localized: "Die Datei fehlt.")) }
    return file
  }

  private func fetch(_ book: Book, into folder: URL, progress: @escaping (Double) -> Void) async throws {
    guard let client = ServerStore.shared.client(for: book.serverID) else { throw AppError(String(localized: "Der Server ist nicht mehr eingerichtet.")) }
    try? fm.removeItem(at: folder)
    try fm.createDirectory(at: folder, withIntermediateDirectories: true)
    do {
      if let pages = client.pageRequests(for: book), book.komga?.mediaType.contains("zip") != true {
        try await fetchPages(pages, into: folder.appendingPathComponent("book.cbz"), progress: progress)
      } else {
        guard let link = book.preferredLink else { throw AppError(String(localized: "Für dieses Buch gibt es keine Datei.")) }
        var request = client.request(link.url)
        request.timeoutInterval = 120
        var ext = link.format.fileExtension
        if link.format == .kepub { ext = "epub" }
        if link.format == .cbz && book.komga != nil { ext = "cbz" }
        try await Transfer.download(request, to: folder.appendingPathComponent("book.\(ext)"), expected: link.size, progress: progress)
      }
      if let cover = book.coverURL, let data = try? await HTTP.data(client.request(cover)).0, UIImage(data: data) != nil {
        try? data.write(to: folder.appendingPathComponent("cover.jpg"))
      }
      try book.id.write(to: folder.appendingPathComponent("id.txt"), atomically: true, encoding: .utf8)
      fm.createFile(atPath: folder.appendingPathComponent(".complete").path, contents: nil)
    } catch {
      try? fm.removeItem(at: folder)
      throw error
    }
  }

  /// Fetches page images one by one and stores them as a CBZ.
  private func fetchPages(_ requests: [URLRequest], into file: URL, progress: @escaping (Double) -> Void) async throws {
    let archive = try await Archive(url: file, accessMode: .create)
    for (index, request) in requests.enumerated() {
      try Task.checkCancellation()
      let (data, response) = try await HTTP.data(request)
      let ext: String = {
        switch response.mimeType ?? "" {
        case "image/png": return "png"
        case "image/webp": return "webp"
        case "image/gif": return "gif"
        default: return "jpg"
        }
      }()
      try await archive.addEntry(
        with: String(format: "%04d.%@", index + 1, ext),
        type: .file,
        uncompressedSize: Int64(data.count),
        compressionMethod: .none,
        provider: { position, size in data.subdata(in: Int(position)..<Int(position) + size) }
      )
      progress(Double(index + 1) / Double(requests.count))
    }
  }

  // MARK: Cleanup

  func deleteAll() {
    for task in tasks.values { task.cancel() }
    tasks = [:]
    active = [:]
    try? fm.removeItem(at: downloadsRoot)
    try? fm.removeItem(at: cacheRoot)
    try? fm.createDirectory(at: downloadsRoot, withIntermediateDirectories: true)
    try? fm.createDirectory(at: cacheRoot, withIntermediateDirectories: true)
    downloaded = []
    ImageLoader.shared.clear()
    URLCache.shared.removeAllCachedResponses()
    let temp = fm.temporaryDirectory
    for item in (try? fm.contentsOfDirectory(at: temp, includingPropertiesForKeys: nil)) ?? [] {
      try? fm.removeItem(at: item)
    }
  }

  func deleteAll(serverID: UUID) {
    for root in [downloadsRoot, cacheRoot] {
      try? fm.removeItem(at: root.appendingPathComponent(serverID.uuidString, isDirectory: true))
    }
    downloaded = downloaded.filter { !$0.hasPrefix(serverID.uuidString) }
  }

  func clearCache() {
    try? fm.removeItem(at: cacheRoot)
    try? fm.createDirectory(at: cacheRoot, withIntermediateDirectories: true)
    ImageLoader.shared.clear()
  }

  nonisolated func size(of folder: URL) -> Int64 {
    guard let enumerator = FileManager.default.enumerator(at: folder, includingPropertiesForKeys: [.totalFileAllocatedSizeKey]) else { return 0 }
    var total: Int64 = 0
    for case let url as URL in enumerator {
      total += Int64((try? url.resourceValues(forKeys: [.totalFileAllocatedSizeKey]).totalFileAllocatedSize) ?? 0)
    }
    return total
  }

  func storageUsage() async -> (downloads: Int64, cache: Int64) {
    let downloads = downloadsRoot
    let cache = cacheRoot
    let imageCache = ImageLoader.shared.diskCacheURL
    return await Task.detached { [self] in
      (self.size(of: downloads), self.size(of: cache) + (imageCache.map { self.size(of: $0) } ?? 0))
    }.value
  }
}

/// A file download with progress reporting.
enum Transfer {
  static func download(_ request: URLRequest, to destination: URL, expected: Int64?, progress: @escaping (Double) -> Void) async throws {
    let observer = Observer()
    try await withTaskCancellationHandler {
      try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
        let task = HTTP.session.downloadTask(with: request) { temp, response, error in
          if let error {
            continuation.resume(throwing: error)
            return
          }
          guard let temp, let http = response as? HTTPURLResponse else {
            continuation.resume(throwing: AppError(String(localized: "Download fehlgeschlagen.")))
            return
          }
          guard (200..<300).contains(http.statusCode) else {
            continuation.resume(throwing: HTTPError(status: http.statusCode, url: request.url))
            return
          }
          do {
            try? FileManager.default.removeItem(at: destination)
            try FileManager.default.moveItem(at: temp, to: destination)
            continuation.resume()
          } catch {
            continuation.resume(throwing: error)
          }
        }
        observer.observation = task.progress.observe(\.fractionCompleted) { value, _ in
          var fraction = value.fractionCompleted
          if value.totalUnitCount <= 0, let expected, expected > 0 {
            fraction = Double(value.completedUnitCount) / Double(expected)
          }
          let clamped = min(max(fraction, 0), 1)
          Task { @MainActor in progress(clamped) }
        }
        observer.task = task
        task.resume()
      }
    } onCancel: {
      observer.task?.cancel()
    }
  }

  private final class Observer: @unchecked Sendable {
    var task: URLSessionDownloadTask?
    var observation: NSKeyValueObservation?
  }
}
