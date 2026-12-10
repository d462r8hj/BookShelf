import Foundation

/// A book the user has added, opened or downloaded, with its reading state.
struct LibraryEntry: Codable, Identifiable {
  var book: Book
  var addedAt = Date()
  var lastOpened: Date?
  var position: ReadingPosition?
  /// When the position last changed on this device.
  var positionUpdatedAt: Date?
  /// The position has not reached the server yet.
  var needsSync = false
  var finishedSynced: Bool?

  var id: String { book.id }

  var progress: Double {
    if let position { return position.finished ? 1 : position.progress }
    if book.serverFinished == true { return 1 }
    return book.serverProgress ?? 0
  }

  var isFinished: Bool { position?.finished ?? book.serverFinished ?? false }
  var isStarted: Bool { progress > 0.001 && !isFinished }
}

@MainActor
final class LibraryStore: ObservableObject {
  static let shared = LibraryStore()

  @Published private(set) var entries: [String: LibraryEntry] = [:]

  private let fileURL: URL = {
    let folder = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
    try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    return folder.appendingPathComponent("library.json")
  }()
  private var saveTask: Task<Void, Never>?

  private init() {
    if let data = try? Data(contentsOf: fileURL), let saved = try? JSONDecoder().decode([String: LibraryEntry].self, from: data) {
      entries = saved
    }
  }

  func entry(_ id: String) -> LibraryEntry? { entries[id] }
  func contains(_ book: Book) -> Bool { entries[book.id] != nil }

  /// Books in the library, most recently used first.
  var sortedEntries: [LibraryEntry] {
    entries.values.sorted { ($0.lastOpened ?? $0.addedAt) > ($1.lastOpened ?? $1.addedAt) }
  }

  var currentlyReading: [LibraryEntry] {
    sortedEntries.filter { !$0.isFinished && $0.lastOpened != nil && ServerStore.shared.server($0.book.serverID) != nil }
  }

  func add(_ book: Book) {
    if var entry = entries[book.id] {
      entry.book = merged(entry.book, with: book)
      entries[book.id] = entry
    } else {
      entries[book.id] = LibraryEntry(book: book)
    }
    scheduleSave()
  }

  /// Refreshes the stored copy of a book that is already in the library.
  func refresh(_ book: Book) {
    guard var entry = entries[book.id] else { return }
    entry.book = merged(entry.book, with: book)
    entries[book.id] = entry
    scheduleSave()
  }

  private func merged(_ old: Book, with new: Book) -> Book {
    var book = new
    if book.komga == nil { book.komga = old.komga }
    if book.komga != nil, old.komga?.rightToLeft == true, new.komga?.rightToLeft == false { book.komga?.rightToLeft = true }
    if book.serverFinished == nil { book.serverFinished = old.serverFinished }
    return book
  }

  func remove(_ id: String) {
    entries[id] = nil
    scheduleSave()
  }

  func removeAll(serverID: UUID) {
    entries = entries.filter { $0.value.book.serverID != serverID }
    scheduleSave()
  }

  func markOpened(_ book: Book) {
    add(book)
    entries[book.id]?.lastOpened = Date()
    scheduleSave()
  }

  func updatePosition(_ position: ReadingPosition, for book: Book) {
    if entries[book.id] == nil { add(book) }
    entries[book.id]?.position = position
    entries[book.id]?.positionUpdatedAt = Date()
    entries[book.id]?.needsSync = true
    scheduleSave()
  }

  /// Takes over a position from the server without marking it for upload.
  func applyRemote(_ remote: RemoteProgress, for book: Book) {
    if entries[book.id] == nil { add(book) }
    entries[book.id]?.position = remote.position
    entries[book.id]?.positionUpdatedAt = remote.modified
    entries[book.id]?.needsSync = false
    scheduleSave()
  }

  func markSynced(_ id: String, finished: Bool) {
    entries[id]?.needsSync = false
    entries[id]?.finishedSynced = finished
    scheduleSave()
  }

  func setFinished(_ finished: Bool, for book: Book) {
    if entries[book.id] == nil { add(book) }
    var position = entries[book.id]?.position ?? ReadingPosition(progress: 0)
    position.finished = finished
    if finished { position.progress = 1 } else if position.progress >= 0.999 { position = ReadingPosition(progress: 0) }
    entries[book.id]?.position = position
    entries[book.id]?.positionUpdatedAt = Date()
    entries[book.id]?.book.serverFinished = finished
    scheduleSave()
  }

  private func scheduleSave() {
    saveTask?.cancel()
    saveTask = Task { [weak self] in
      try? await Task.sleep(nanoseconds: 500_000_000)
      guard !Task.isCancelled else { return }
      self?.saveNow()
    }
  }

  func saveNow() {
    if let data = try? JSONEncoder().encode(entries) {
      try? data.write(to: fileURL, options: .atomic)
    }
  }
}
