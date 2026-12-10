import Foundation
import UIKit

/// Komga REST API (https://komga.org/docs/openapi).
@MainActor
final class KomgaClient: LibraryClient {
  let server: ServerConfig
  private let secret: String

  init(server: ServerConfig, secret: String) {
    self.server = server
    self.secret = secret
  }

  var authHeaders: [String: String] {
    server.usesAPIKey ? ["X-API-Key": secret] : ["Authorization": HTTP.basicAuth(server.username, secret)]
  }

  var supportsReadState: Bool { true }

  private func url(_ path: String, _ query: [String: String] = [:]) -> URL {
    server.baseURL.appendingAPIPath(path, query: query.sorted { $0.key < $1.key }.map { URLQueryItem(name: $0.key, value: $0.value) })
  }

  private func ref(_ title: String, _ path: String) -> CatalogRef {
    CatalogRef(serverID: server.id, title: title, path: path)
  }

  // MARK: DTOs

  struct Page<T: Decodable>: Decodable {
    var content: [T]
    var last: Bool?
  }

  struct BookDTO: Decodable {
    struct Media: Decodable {
      var status: String
      var mediaType: String
      var mediaProfile: String?
      var pagesCount: Int
    }
    struct Metadata: Decodable {
      struct Author: Decodable {
        var name: String
        var role: String
      }
      var title: String
      var summary: String?
      var number: String?
      var authors: [Author]?
      var releaseDate: String?
      var tags: [String]?
    }
    struct Progress: Decodable {
      var page: Int
      var completed: Bool
    }
    var id: String
    var seriesId: String?
    var seriesTitle: String?
    var name: String
    var sizeBytes: Int64?
    var oneshot: Bool?
    var media: Media
    var metadata: Metadata
    var readProgress: Progress?
  }

  struct SeriesDTO: Decodable {
    struct Metadata: Decodable {
      var title: String
      var readingDirection: String?
    }
    var id: String
    var name: String
    var booksCount: Int
    var booksReadCount: Int?
    var metadata: Metadata
  }

  struct LibraryDTO: Decodable {
    var id: String
    var name: String
  }

  struct CollectionDTO: Decodable {
    var id: String
    var name: String
    var seriesIds: [String]?
    var bookIds: [String]?
  }

  // MARK: Mapping

  private func book(_ dto: BookDTO) -> Book {
    let format: BookFormat = {
      switch dto.media.mediaProfile {
      case "EPUB": return .epub
      case "PDF": return .pdf
      default: return BookFormat(mimeType: dto.media.mediaType, title: dto.name)
      }
    }()
    var authors = (dto.metadata.authors ?? []).filter { ["writer", "author"].contains($0.role.lowercased()) }.map(\.name)
    if authors.isEmpty { authors = (dto.metadata.authors ?? []).map(\.name) }
    var unique: [String] = []
    for author in authors where !unique.contains(author) { unique.append(author) }

    var progress: Double?
    if let read = dto.readProgress {
      progress = read.completed ? 1 : (dto.media.pagesCount > 0 ? Double(read.page) / Double(dto.media.pagesCount) : 0)
    }
    return Book(
      serverID: server.id,
      remoteID: dto.id,
      title: dto.metadata.title,
      authors: unique,
      series: dto.oneshot == true ? nil : dto.seriesTitle,
      seriesIndex: dto.oneshot == true ? nil : dto.metadata.number,
      summary: dto.metadata.summary?.nilIfEmpty,
      coverURL: url("/api/v1/books/\(dto.id)/thumbnail"),
      links: [BookLink(format: format, url: url("/api/v1/books/\(dto.id)/file"), size: dto.sizeBytes)],
      komga: KomgaInfo(
        profile: dto.media.mediaProfile ?? "DIVINA",
        pageCount: dto.media.pagesCount,
        mediaType: dto.media.mediaType,
        seriesID: dto.seriesId
      ),
      published: dto.metadata.releaseDate,
      tags: dto.metadata.tags ?? [],
      serverProgress: progress,
      serverFinished: dto.readProgress?.completed
    )
  }

  private func books(_ path: String, _ query: [String: String]) async throws -> (books: [Book], last: Bool) {
    let page = try await getJSON(Page<BookDTO>.self, url(path, query))
    let ready = page.content.filter { $0.media.status == "READY" }
    return (ready.map(book), page.last ?? true)
  }

  // MARK: LibraryClient

  func validate() async throws {
    _ = try await getData(url("/api/v2/users/me"))
  }

  func homeShelves() async throws -> [Shelf] {
    async let progress = books("/api/v1/books", ["read_status": "IN_PROGRESS", "sort": "readProgress.readDate,desc", "size": "20"])
    async let deck = books("/api/v1/books/ondeck", ["size": "20"])
    async let latest = books("/api/v1/books/latest", ["size": "20"])
    let (p, d, l) = try await (progress, deck, latest)
    return [
      Shelf(id: "\(server.id)-progress", title: String(localized: "Weiterlesen"), books: p.books, more: ref(String(localized: "Weiterlesen"), "inprogress")),
      Shelf(id: "\(server.id)-deck", title: String(localized: "Als Nächstes"), books: d.books, more: ref(String(localized: "Als Nächstes"), "ondeck")),
      Shelf(id: "\(server.id)-latest", title: String(localized: "Neu hinzugefügt"), books: l.books, more: ref(String(localized: "Neu hinzugefügt"), "latest")),
    ].filter { !$0.books.isEmpty }
  }

  func catalog(_ ref: CatalogRef?) async throws -> CatalogPage {
    guard let ref else { return try await root() }
    let size = "40"
    let page = String(ref.page)
    let parts = ref.path.split(separator: "/", maxSplits: 1).map(String.init)
    let kind = parts[0]
    let id = parts.count > 1 ? parts[1] : ""

    func bookPage(_ path: String, _ query: [String: String]) async throws -> CatalogPage {
      var query = query
      query["page"] = page
      query["size"] = size
      let result = try await books(path, query)
      return CatalogPage(title: ref.title, books: result.books, next: result.last ? nil : ref.next())
    }

    func seriesPage(_ query: [String: String], path: String = "/api/v1/series") async throws -> CatalogPage {
      var query = query
      query["page"] = page
      query["size"] = size
      let result = try await getJSON(Page<SeriesDTO>.self, url(path, query))
      let folders = result.content.map { series in
        CatalogFolder(
          ref: self.ref(series.metadata.title, "series/\(series.id)"),
          subtitle: series.booksCount == 1 ? String(localized: "1 Buch") : String(localized: "\(series.booksCount) Bücher"),
          coverURL: url("/api/v1/series/\(series.id)/thumbnail")
        )
      }
      return CatalogPage(title: ref.title, folders: folders, next: (result.last ?? true) ? nil : ref.next())
    }

    switch kind {
    case "inprogress":
      return try await bookPage("/api/v1/books", ["read_status": "IN_PROGRESS", "sort": "readProgress.readDate,desc"])
    case "ondeck":
      return try await bookPage("/api/v1/books/ondeck", [:])
    case "latest":
      return try await bookPage("/api/v1/books/latest", [:])
    case "library":
      return try await seriesPage(["library_id": id, "sort": "metadata.titleSort,asc"])
    case "librarybooks":
      return try await bookPage("/api/v1/books", ["library_id": id, "sort": "metadata.title,asc"])
    case "series":
      return try await bookPage("/api/v1/series/\(id)/books", ["sort": "metadata.numberSort,asc"])
    case "collections":
      let result = try await getJSON(Page<CollectionDTO>.self, url("/api/v1/collections", ["unpaged": "true"]))
      let folders = result.content.map {
        CatalogFolder(ref: self.ref($0.name, "collection/\($0.id)"), subtitle: nil, coverURL: url("/api/v1/collections/\($0.id)/thumbnail"))
      }
      return CatalogPage(title: ref.title, folders: folders)
    case "collection":
      return try await seriesPage([:], path: "/api/v1/collections/\(id)/series")
    case "readlists":
      let result = try await getJSON(Page<CollectionDTO>.self, url("/api/v1/readlists", ["unpaged": "true"]))
      let folders = result.content.map {
        CatalogFolder(ref: self.ref($0.name, "readlist/\($0.id)"), subtitle: nil, coverURL: url("/api/v1/readlists/\($0.id)/thumbnail"))
      }
      return CatalogPage(title: ref.title, folders: folders)
    case "readlist":
      return try await bookPage("/api/v1/readlists/\(id)/books", [:])
    default:
      throw AppError(String(localized: "Unbekannter Katalogeintrag."))
    }
  }

  private func root() async throws -> CatalogPage {
    let libraries = try await getJSON([LibraryDTO].self, url("/api/v1/libraries"))
    var folders = [
      CatalogFolder(ref: ref(String(localized: "Weiterlesen"), "inprogress"), symbol: "book"),
      CatalogFolder(ref: ref(String(localized: "Als Nächstes"), "ondeck"), symbol: "text.book.closed"),
      CatalogFolder(ref: ref(String(localized: "Neu hinzugefügt"), "latest"), symbol: "sparkles"),
    ]
    for library in libraries {
      folders.append(CatalogFolder(ref: ref(library.name, "library/\(library.id)"), subtitle: String(localized: "Serien"), symbol: "books.vertical"))
      folders.append(CatalogFolder(ref: ref(String(localized: "\(library.name): Alle Bücher"), "librarybooks/\(library.id)"), subtitle: String(localized: "Bücher"), symbol: "book.closed"))
    }
    folders.append(CatalogFolder(ref: ref(String(localized: "Sammlungen"), "collections"), symbol: "square.stack"))
    folders.append(CatalogFolder(ref: ref(String(localized: "Leselisten"), "readlists"), symbol: "list.bullet.rectangle"))
    return CatalogPage(title: server.displayName, folders: folders)
  }

  func search(_ query: String) async throws -> [Book] {
    try await books("/api/v1/books", ["search": query, "size": "40"]).books
  }

  func reload(_ book: Book) async throws -> Book {
    var result = self.book(try await getJSON(BookDTO.self, url("/api/v1/books/\(book.remoteID)")))
    if let seriesID = result.komga?.seriesID,
      let series = try? await getJSON(SeriesDTO.self, url("/api/v1/series/\(seriesID)"))
    {
      result.komga?.rightToLeft = series.metadata.readingDirection == "RIGHT_TO_LEFT"
    }
    return result
  }

  // MARK: Progress

  private struct R2Progression: Codable {
    struct Device: Codable {
      var id: String
      var name: String
    }
    struct Locator: Codable {
      struct Locations: Codable {
        var progression: Double?
        var totalProgression: Double?
        var position: Int?
        var fragments: [String]?
      }
      var href: String
      var type: String
      var title: String?
      var locations: Locations?
    }
    var device: Device
    var locator: Locator
    var modified: String
  }

  func remoteProgress(for book: Book, localFile: URL?) async throws -> RemoteProgress? {
    var request = request(url("/api/v1/books/\(book.remoteID)/progression"))
    request.setValue("application/json", forHTTPHeaderField: "Accept")
    let (data, response) = try await HTTP.data(request)
    guard response.statusCode == 200, !data.isEmpty else { return nil }
    let progression = try HTTP.jsonDecoder.decode(R2Progression.self, from: data)
    guard let modified = HTTP.parseDate(progression.modified) else { return nil }
    let locations = progression.locator.locations
    var position = ReadingPosition(progress: locations?.totalProgression ?? 0)
    if book.komga?.profile == "EPUB" {
      position.href = progression.locator.href
      position.progression = locations?.progression
      if let json = try? JSONEncoder().encode(progression.locator) {
        position.locatorJSON = String(data: json, encoding: .utf8)
      }
    } else {
      position.page = locations?.position
      position.pageCount = book.komga?.pageCount
      if let page = locations?.position, let count = book.komga?.pageCount, count > 0 {
        position.progress = Double(page) / Double(count)
      }
    }
    if let readBook = try? await getJSON(BookDTO.self, url("/api/v1/books/\(book.remoteID)")), readBook.readProgress?.completed == true {
      position.finished = true
      position.progress = 1
    }
    return RemoteProgress(position: position, modified: modified)
  }

  func pushProgress(_ position: ReadingPosition, for book: Book, localFile: URL?) async throws {
    let isEPUB = book.komga?.profile == "EPUB"
    var locator: R2Progression.Locator
    if isEPUB {
      guard let href = position.href else { return }
      locator = R2Progression.Locator(
        href: href,
        type: "application/xhtml+xml",
        locations: .init(progression: position.progression ?? 0, totalProgression: position.progress)
      )
    } else {
      guard let page = position.page else { return }
      locator = R2Progression.Locator(
        href: "",
        type: "",
        locations: .init(totalProgression: position.progress, position: page)
      )
    }
    if isEPUB, let json = position.locatorJSON?.data(using: .utf8),
      let decoded = try? JSONDecoder().decode(R2Progression.Locator.self, from: json)
    {
      locator.type = decoded.type
      locator.title = decoded.title
    }
    let body = R2Progression(
      device: .init(id: DeviceInfo.id, name: DeviceInfo.name),
      locator: locator,
      modified: HTTP.isoFormatter.string(from: Date())
    )
    var request = request(url("/api/v1/books/\(book.remoteID)/progression"), method: "PUT")
    request.setValue("application/json", forHTTPHeaderField: "Content-Type")
    request.httpBody = try JSONEncoder().encode(body)
    _ = try await HTTP.data(request)
    if position.finished {
      try await setFinished(true, for: book)
    }
  }

  func setFinished(_ finished: Bool, for book: Book) async throws {
    if finished {
      var request = request(url("/api/v1/books/\(book.remoteID)/read-progress"), method: "PATCH")
      request.setValue("application/json", forHTTPHeaderField: "Content-Type")
      request.httpBody = try JSONSerialization.data(withJSONObject: ["completed": true])
      _ = try await HTTP.data(request)
    } else {
      _ = try await HTTP.data(request(url("/api/v1/books/\(book.remoteID)/read-progress"), method: "DELETE"))
    }
  }

  func pageRequests(for book: Book) -> [URLRequest]? {
    guard let info = book.komga, info.isDivina, info.pageCount > 0 else { return nil }
    return (1...info.pageCount).map { request(url("/api/v1/books/\(book.remoteID)/pages/\($0)")) }
  }
}

enum DeviceInfo {
  static var id: String {
    if let id = UserDefaults.standard.string(forKey: "deviceID") { return id }
    let id = UUID().uuidString
    UserDefaults.standard.set(id, forKey: "deviceID")
    return id
  }

  @MainActor static var name: String { "BookShelf (\(UIDevice.current.model))" }
}
