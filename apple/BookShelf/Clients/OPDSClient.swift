import Foundation

/// Any OPDS 1.x catalog. Calibre-Web builds on this.
@MainActor
class OPDSClient: LibraryClient {
  let server: ServerConfig
  let secret: String
  let kosync: KOSyncClient?
  private var searchTemplate: String?

  init(server: ServerConfig, secret: String, kosync: KOSyncClient?) {
    self.server = server
    self.secret = secret
    self.kosync = kosync
  }

  var authHeaders: [String: String] {
    server.username.isEmpty ? [:] : ["Authorization": HTTP.basicAuth(server.username, secret)]
  }

  var supportsReadState: Bool { false }

  var rootURL: URL { server.baseURL }

  func ref(_ title: String, _ url: URL) -> CatalogRef {
    CatalogRef(serverID: server.id, title: title, path: url.absoluteString)
  }

  func feed(_ url: URL) async throws -> OPDSFeed {
    var request = request(url)
    request.setValue("application/atom+xml, application/xml;q=0.9, */*;q=0.5", forHTTPHeaderField: "Accept")
    let (data, response) = try await HTTP.data(request)
    return try OPDSFeed.parse(data, baseURL: response.url ?? url)
  }

  func page(from feed: OPDSFeed, title: String) -> CatalogPage {
    var page = CatalogPage(title: feed.title.nilIfEmpty ?? title)
    for entry in feed.entries {
      if !entry.acquisitionLinks.isEmpty {
        page.books.append(book(from: entry))
      } else if let link = entry.navigationLink {
        page.folders.append(
          CatalogFolder(
            ref: ref(entry.title, link.href),
            subtitle: entry.summary ?? entry.content.map(Self.plainText)?.nilIfEmpty,
            coverURL: entry.imageLink?.href
          )
        )
      }
    }
    if let next = feed.nextURL {
      page.next = ref(title, next)
    }
    return page
  }

  func book(from entry: OPDSFeed.Entry) -> Book {
    let links = entry.acquisitionLinks.map {
      BookLink(format: BookFormat(mimeType: $0.type, title: $0.title ?? $0.href.pathExtension), url: $0.href, size: $0.length)
    }
    return Book(
      serverID: server.id,
      remoteID: remoteID(for: entry),
      title: entry.title,
      authors: entry.authors,
      series: entry.seriesName,
      seriesIndex: entry.seriesIndex,
      summary: (entry.summary ?? entry.content.map(Self.plainText))?.nilIfEmpty,
      coverURL: entry.imageLink?.href,
      links: links,
      published: entry.published,
      publisher: entry.publisher,
      tags: entry.categories
    )
  }

  func remoteID(for entry: OPDSFeed.Entry) -> String {
    entry.id.nilIfEmpty ?? entry.acquisitionLinks.first?.href.absoluteString ?? entry.title
  }

  static func plainText(_ html: String) -> String {
    var text = html.replacingOccurrences(of: "<br\\s*/?>", with: "\n", options: .regularExpression)
    text = text.replacingOccurrences(of: "</p>", with: "\n\n")
    text = text.replacingOccurrences(of: "<[^>]+>", with: "", options: .regularExpression)
    for (entity, value) in ["&amp;": "&", "&lt;": "<", "&gt;": ">", "&quot;": "\"", "&#39;": "'", "&nbsp;": " "] {
      text = text.replacingOccurrences(of: entity, with: value)
    }
    return text.replacingOccurrences(of: "\n{3,}", with: "\n\n", options: .regularExpression)
      .trimmingCharacters(in: .whitespacesAndNewlines)
  }

  // MARK: LibraryClient

  func validate() async throws {
    _ = try await feed(rootURL)
    if let kosync { try await kosync.validate() }
  }

  func homeShelves() async throws -> [Shelf] {
    let root = try await feed(rootURL)
    let keywords = ["neu", "new", "recent", "latest", "aktuell"]
    guard
      let entry = root.entries.first(where: { entry in keywords.contains { entry.title.lowercased().contains($0) } }),
      let link = entry.navigationLink
    else { return [] }
    let books = page(from: try await feed(link.href), title: entry.title).books
    return books.isEmpty ? [] : [Shelf(id: "\(server.id)-new", title: entry.title, books: Array(books.prefix(20)), more: ref(entry.title, link.href))]
  }

  func catalog(_ ref: CatalogRef?) async throws -> CatalogPage {
    guard let ref else { return page(from: try await feed(rootURL), title: server.displayName) }
    guard let url = URL(string: ref.path) else { throw AppError(String(localized: "Ungültige Adresse.")) }
    return page(from: try await feed(url), title: ref.title)
  }

  func searchURL(_ query: String) async throws -> URL? {
    if searchTemplate == nil {
      let root = try await feed(rootURL)
      if let link = root.links.first(where: { $0.rel == "search" && $0.href.absoluteString.removingPercentEncoding?.contains("{searchTerms}") == true }) {
        searchTemplate = link.href.absoluteString.removingPercentEncoding
      } else if let link = root.searchLink {
        let data = try await getData(link.href)
        if let template = OPDSFeed.openSearchTemplate(data) {
          searchTemplate = URL(string: template, relativeTo: link.href)?.absoluteString.removingPercentEncoding ?? template
        }
      }
    }
    guard let template = searchTemplate else { return nil }
    let encoded = query.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed.subtracting(CharacterSet(charactersIn: "/?&=+"))) ?? query
    var filled = template.replacingOccurrences(of: "{searchTerms}", with: encoded)
    filled = filled.replacingOccurrences(of: "\\{[^}]*\\?\\}", with: "", options: .regularExpression)
    return URL(string: filled)
  }

  func search(_ query: String) async throws -> [Book] {
    guard let url = try await searchURL(query) else { return [] }
    return page(from: try await feed(url), title: query).books
  }

  func reload(_ book: Book) async throws -> Book { book }

  // MARK: Progress through KOReader sync

  func remoteProgress(for book: Book, localFile: URL?) async throws -> RemoteProgress? {
    guard let kosync, let localFile, let digest = Hashing.koreaderDigest(of: localFile) else { return nil }
    return try await kosync.progress(document: digest, isPaged: !(book.format == .epub || book.format.needsConversion || book.format == .kepub))
  }

  func pushProgress(_ position: ReadingPosition, for book: Book, localFile: URL?) async throws {
    guard let kosync, let localFile, let digest = Hashing.koreaderDigest(of: localFile) else { return }
    try await kosync.push(document: digest, position: position)
  }

  func setFinished(_ finished: Bool, for book: Book) async throws {}

  func pageRequests(for book: Book) -> [URLRequest]? { nil }
}

/// KOReader sync protocol (koreader-sync-server, Calibre-Web-Automated, Komga's /koreader).
final class KOSyncClient {
  let baseURL: URL
  let user: String
  let password: String

  init(baseURL: URL, user: String, password: String) {
    self.baseURL = baseURL
    self.user = user
    self.password = password
  }

  private func request(_ path: String, method: String = "GET") -> URLRequest {
    var request = URLRequest(url: baseURL.appendingAPIPath(path))
    request.httpMethod = method
    request.setValue(user, forHTTPHeaderField: "x-auth-user")
    request.setValue(Hashing.md5Hex(Data(password.utf8)), forHTTPHeaderField: "x-auth-key")
    request.setValue("application/vnd.koreader.v1+json", forHTTPHeaderField: "Accept")
    return request
  }

  func validate() async throws {
    _ = try await HTTP.data(request("/users/auth"))
  }

  private struct Progress: Codable {
    var document: String
    var progress: String?
    var percentage: Double?
    var device: String?
    var device_id: String?
    var timestamp: Double?
  }

  func progress(document: String, isPaged: Bool) async throws -> RemoteProgress? {
    let (data, _) = try await HTTP.data(request("/syncs/progress/\(document)"))
    guard let progress = try? JSONDecoder().decode(Progress.self, from: data), let percentage = progress.percentage else { return nil }
    if progress.device_id == DeviceInfo.id { return nil }
    var position = ReadingPosition(progress: percentage)
    if let value = progress.progress {
      if isPaged {
        position.page = Int(value)
      } else if let range = value.range(of: #"DocFragment\[(\d+)\]"#, options: .regularExpression) {
        let digits = value[range].filter(\.isNumber)
        position.resourceIndex = Int(digits).map { $0 - 1 }
      }
    }
    position.finished = percentage >= 0.999
    let modified = progress.timestamp.map { Date(timeIntervalSince1970: $0) } ?? .distantPast
    return RemoteProgress(position: position, modified: modified)
  }

  func push(document: String, position: ReadingPosition) async throws {
    let progress: String
    if let page = position.page {
      progress = String(page)
    } else if let index = position.resourceIndex {
      progress = "/body/DocFragment[\(index + 1)].0"
    } else {
      return
    }
    let body = Progress(
      document: document, progress: progress, percentage: (position.progress * 10000).rounded() / 10000,
      device: await DeviceInfo.name, device_id: DeviceInfo.id)
    var request = request("/syncs/progress", method: "PUT")
    request.setValue("application/json", forHTTPHeaderField: "Content-Type")
    request.httpBody = try JSONEncoder().encode(body)
    _ = try await HTTP.data(request)
  }
}
