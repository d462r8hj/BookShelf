import Foundation

/// Keeps reading positions in step with the servers.
@MainActor
final class SyncService {
  static let shared = SyncService()

  private var pushTasks: [String: Task<Void, Never>] = [:]
  private var flushing = false

  private init() {}

  /// Picks the newer of the local and the server position when a book is opened.
  /// Where the reader opens. A finished book opens at the beginning again ("Erneut lesen").
  func startPosition(for book: Book, localFile: URL?) async -> ReadingPosition? {
    let position = await storedPosition(for: book, localFile: localFile)
    if let position, position.finished || position.progress >= 0.999 { return nil }
    return position
  }

  private func storedPosition(for book: Book, localFile: URL?) async -> ReadingPosition? {
    let local = LibraryStore.shared.entry(book.id)
    guard let client = ServerStore.shared.client(for: book.serverID) else { return local?.position }
    let remote: RemoteProgress? = await withTimeout(seconds: 6) {
      try? await client.remoteProgress(for: book, localFile: localFile)
    } ?? nil
    guard let remote else { return local?.position }
    let localDate = local?.positionUpdatedAt ?? .distantPast
    if local?.position == nil || (remote.modified > localDate.addingTimeInterval(1) && local?.needsSync != true) {
      LibraryStore.shared.applyRemote(remote, for: book)
      return remote.position
    }
    return local?.position
  }

  func positionChanged(_ position: ReadingPosition, for book: Book, localFile: URL?) {
    LibraryStore.shared.updatePosition(position, for: book)
    pushTasks[book.id]?.cancel()
    pushTasks[book.id] = Task { [weak self] in
      try? await Task.sleep(nanoseconds: 3_000_000_000)
      guard !Task.isCancelled else { return }
      await self?.push(book.id, localFile: localFile)
    }
  }

  /// Sends a position now (e.g. when the reader closes).
  func pushNow(_ bookID: String, localFile: URL?) {
    pushTasks[bookID]?.cancel()
    pushTasks[bookID] = Task { [weak self] in
      await self?.push(bookID, localFile: localFile)
    }
  }

  private func push(_ id: String, localFile: URL?) async {
    defer { pushTasks[id] = nil }
    guard let entry = LibraryStore.shared.entry(id), entry.needsSync, var position = entry.position,
      let client = ServerStore.shared.client(for: entry.book.serverID)
    else { return }
    // Report "finished" only once.
    if position.finished && entry.finishedSynced == true { position.finished = false }
    do {
      try await client.pushProgress(position, for: entry.book, localFile: localFile ?? DownloadManager.shared.localFile(for: entry.book))
      LibraryStore.shared.markSynced(id, finished: entry.position?.finished ?? false)
    } catch {
      // Stays marked; flushPending retries later.
    }
  }

  /// Retries positions that did not reach their server yet.
  func flushPending() async {
    guard !flushing else { return }
    flushing = true
    defer { flushing = false }
    for entry in LibraryStore.shared.entries.values where entry.needsSync && pushTasks[entry.id] == nil {
      await push(entry.id, localFile: nil)
    }
  }

  func setFinished(_ finished: Bool, for book: Book) async throws {
    LibraryStore.shared.setFinished(finished, for: book)
    guard let client = ServerStore.shared.client(for: book.serverID), client.supportsReadState else { return }
    try await client.setFinished(finished, for: book)
    LibraryStore.shared.markSynced(book.id, finished: finished)
  }
}

func withTimeout<T>(seconds: Double, _ operation: @escaping () async -> T) async -> T? {
  await withTaskGroup(of: T?.self) { group in
    group.addTask { await operation() }
    group.addTask {
      try? await Task.sleep(nanoseconds: UInt64(seconds * 1_000_000_000))
      return nil
    }
    let first = await group.next() ?? nil
    group.cancelAll()
    return first
  }
}
