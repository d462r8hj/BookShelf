import Foundation

/// Calibre-Web: browsing and downloads through its OPDS feed,
/// the read flag through the web interface (session login with CSRF token).
@MainActor
final class CalibreWebClient: OPDSClient {
  private lazy var webSession: URLSession = {
    let config = URLSessionConfiguration.ephemeral
    config.timeoutIntervalForRequest = 30
    config.httpCookieAcceptPolicy = .always
    return URLSession(configuration: config)
  }()
  private var loggedIn = false

  override var rootURL: URL { server.baseURL.appendingAPIPath("/opds") }
  override var supportsReadState: Bool { true }

  private func opds(_ path: String) -> URL { server.baseURL.appendingAPIPath("/opds" + path) }

  override func homeShelves() async throws -> [Shelf] {
    async let new = feed(opds("/new"))
    async let discover = feed(opds("/discover"))
    let newBooks = page(from: try await new, title: String(localized: "Neu hinzugefügt")).books
    let discoverBooks = (try? await discover).map { page(from: $0, title: String(localized: "Entdecken")).books } ?? []
    return [
      Shelf(id: "\(server.id)-new", title: String(localized: "Neu hinzugefügt"), books: Array(newBooks.prefix(20)), more: ref(String(localized: "Neu hinzugefügt"), opds("/new"))),
      Shelf(id: "\(server.id)-discover", title: String(localized: "Entdecken"), books: Array(discoverBooks.prefix(20)), more: ref(String(localized: "Entdecken"), opds("/discover"))),
    ].filter { !$0.books.isEmpty }
  }

  override func catalog(_ ref: CatalogRef?) async throws -> CatalogPage {
    var page = try await super.catalog(ref)
    if ref == nil {
      page.title = server.displayName
      page.folders = page.folders.map { folder in
        var folder = folder
        folder.symbol = Self.symbol(for: folder.ref.path)
        folder.subtitle = nil
        return folder
      }
    }
    return page
  }

  private static func symbol(for path: String) -> String {
    let rules: [(String, String)] = [
      ("/opds/books", "textformat.abc"), ("/opds/hot", "flame"), ("/opds/new", "sparkles"),
      ("/opds/discover", "shuffle"), ("/opds/rated", "star"), ("/opds/readbooks", "checkmark.circle"),
      ("/opds/unreadbooks", "circle"), ("/opds/author", "person.2"), ("/opds/publisher", "building.2"),
      ("/opds/category", "tag"), ("/opds/series", "books.vertical"), ("/opds/language", "globe"),
      ("/opds/ratings", "star.leadinghalf.filled"), ("/opds/formats", "doc"), ("/opds/shelfindex", "bookmark"),
    ]
    return rules.first { path.contains($0.0) }?.1 ?? "folder"
  }

  override func search(_ query: String) async throws -> [Book] {
    let encoded = query.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed.subtracting(CharacterSet(charactersIn: "/?&=+"))) ?? query
    guard let url = URL(string: rootURL.absoluteString + "/search/" + encoded) else { return [] }
    return page(from: try await feed(url), title: query).books
  }

  /// Calibre-Web's numeric book id, taken from the download or cover link.
  override func remoteID(for entry: OPDSFeed.Entry) -> String {
    for link in entry.acquisitionLinks + entry.links {
      let parts = link.href.path.split(separator: "/")
      if let index = parts.firstIndex(where: { $0 == "download" || $0 == "cover" }), index + 1 < parts.count, Int(parts[index + 1]) != nil {
        return String(parts[index + 1])
      }
    }
    return super.remoteID(for: entry)
  }

  override func book(from entry: OPDSFeed.Entry) -> Book {
    var book = super.book(from: entry)
    guard let content = entry.content.map(Self.plainText) else { return book }
    var summary: [String] = []
    for line in content.components(separatedBy: "\n") {
      let trimmed = line.trimmingCharacters(in: .whitespaces)
      if trimmed.hasPrefix("SERIES:") {
        let value = trimmed.dropFirst("SERIES:".count).trimmingCharacters(in: .whitespaces)
        if let open = value.lastIndex(of: "["), value.hasSuffix("]") {
          book.series = String(value[..<open]).trimmingCharacters(in: .whitespaces)
          let index = value[value.index(after: open)..<value.index(before: value.endIndex)]
          if let number = Double(index) {
            book.seriesIndex = number == number.rounded() ? String(Int(number)) : String(number)
          }
        } else {
          book.series = value
        }
      } else if trimmed.hasPrefix("TAGS:") || trimmed.hasPrefix("RATING:") {
        continue
      } else {
        summary.append(line)
      }
    }
    book.summary = summary.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines).nilIfEmpty
    return book
  }

  // MARK: Read flag through the web interface

  private func csrfToken(in html: String) -> String? {
    guard let range = html.range(of: #"name="csrf_token" value="([^"]+)""#, options: .regularExpression) else { return nil }
    let match = html[range]
    guard let start = match.range(of: "value=\"")?.upperBound else { return nil }
    return String(match[start...].dropLast())
  }

  private func webGet(_ path: String) async throws -> (String, URL?) {
    let (data, response) = try await HTTP.data(URLRequest(url: server.baseURL.appendingAPIPath(path)), session: webSession)
    return (String(data: data, encoding: .utf8) ?? "", response.url)
  }

  private func login() async throws {
    let (html, _) = try await webGet("/login")
    guard let token = csrfToken(in: html) else { throw AppError(String(localized: "Anmeldung bei Calibre-Web nicht möglich.")) }
    var request = URLRequest(url: server.baseURL.appendingAPIPath("/login"))
    request.httpMethod = "POST"
    request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
    request.httpBody = Self.form(["username": server.username, "password": secret, "csrf_token": token, "remember_me": "on", "next": "/"])
    let (data, response) = try await HTTP.data(request, session: webSession)
    let body = String(data: data, encoding: .utf8) ?? ""
    if response.url?.path.hasSuffix("/login") == true || body.contains("id=\"password\"") {
      throw AppError(String(localized: "Anmeldung bei Calibre-Web fehlgeschlagen."))
    }
    loggedIn = true
  }

  private static func form(_ fields: [String: String]) -> Data {
    var allowed = CharacterSet.alphanumerics
    allowed.insert(charactersIn: "-._~")
    return Data(
      fields.map { "\($0.key)=\($0.value.addingPercentEncoding(withAllowedCharacters: allowed) ?? "")" }
        .joined(separator: "&").utf8)
  }

  /// Loads the book's web page; logs in first if needed.
  private func detailPage(_ book: Book) async throws -> String {
    if !loggedIn { try await login() }
    var (html, url) = try await webGet("/book/\(book.remoteID)")
    if url?.path.contains("/login") == true {
      try await login()
      (html, url) = try await webGet("/book/\(book.remoteID)")
    }
    return html
  }

  private func isRead(in html: String) -> Bool? {
    guard let range = html.range(of: #"<input id="have_read_cb"[^>]*>"#, options: .regularExpression) else { return nil }
    return html[range].contains("checked>") || html[range].range(of: #"\schecked[\s>/]"#, options: .regularExpression) != nil
  }

  override func reload(_ book: Book) async throws -> Book {
    var book = book
    if let html = try? await detailPage(book), let read = isRead(in: html) {
      book.serverFinished = read
    }
    return book
  }

  override func setFinished(_ finished: Bool, for book: Book) async throws {
    let html = try await detailPage(book)
    guard let read = isRead(in: html), let token = csrfToken(in: html) else {
      throw AppError(String(localized: "Der Gelesen-Status konnte nicht geändert werden."))
    }
    guard read != finished else { return }
    var request = URLRequest(url: server.baseURL.appendingAPIPath("/ajax/toggleread/\(book.remoteID)"))
    request.httpMethod = "POST"
    request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
    request.setValue(token, forHTTPHeaderField: "X-CSRFToken")
    request.httpBody = Self.form(["csrf_token": token])
    _ = try await HTTP.data(request, session: webSession)
  }

  override func pushProgress(_ position: ReadingPosition, for book: Book, localFile: URL?) async throws {
    try await super.pushProgress(position, for: book, localFile: localFile)
    if position.finished {
      try await setFinished(true, for: book)
    }
  }
}
