import CryptoKit
import Foundation

struct HTTPError: LocalizedError {
  var status: Int
  var url: URL?

  var errorDescription: String? {
    switch status {
    case 401: return String(localized: "Anmeldung fehlgeschlagen. Bitte Benutzername und Passwort prüfen.")
    case 403: return String(localized: "Keine Berechtigung für diesen Inhalt.")
    case 404: return String(localized: "Nicht gefunden (\(url?.path ?? "")).")
    case 500...599: return String(localized: "Serverfehler (\(status)).")
    default: return String(localized: "Unerwartete Antwort des Servers (\(status)).")
    }
  }
}

struct AppError: LocalizedError {
  var message: String
  init(_ message: String) { self.message = message }
  var errorDescription: String? { message }
}

enum HTTP {
  static let session: URLSession = {
    let config = URLSessionConfiguration.default
    config.timeoutIntervalForRequest = 30
    config.httpCookieStorage = nil
    config.httpShouldSetCookies = false
    config.requestCachePolicy = .reloadIgnoringLocalCacheData
    return URLSession(configuration: config)
  }()

  static func data(_ request: URLRequest, session: URLSession = HTTP.session) async throws -> (Data, HTTPURLResponse) {
    let (data, response) = try await session.data(for: request)
    guard let http = response as? HTTPURLResponse else { throw AppError(String(localized: "Keine gültige Antwort vom Server.")) }
    guard (200..<300).contains(http.statusCode) else { throw HTTPError(status: http.statusCode, url: request.url) }
    return (data, http)
  }

  static func basicAuth(_ user: String, _ password: String) -> String {
    "Basic " + Data("\(user):\(password)".utf8).base64EncodedString()
  }

  static let isoFormatter: ISO8601DateFormatter = {
    let formatter = ISO8601DateFormatter()
    formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    return formatter
  }()

  static func parseDate(_ string: String?) -> Date? {
    guard let string else { return nil }
    if let date = isoFormatter.date(from: string) { return date }
    let plain = ISO8601DateFormatter()
    if let date = plain.date(from: string) { return date }
    // Komga sometimes sends local date-times without a zone.
    let local = DateFormatter()
    local.locale = Locale(identifier: "en_US_POSIX")
    for format in ["yyyy-MM-dd'T'HH:mm:ss.SSSSSS", "yyyy-MM-dd'T'HH:mm:ss.SSS", "yyyy-MM-dd'T'HH:mm:ss"] {
      local.dateFormat = format
      if let date = local.date(from: string) { return date }
    }
    return nil
  }

  static let jsonDecoder = JSONDecoder()
}

extension URL {
  /// Appends a path like "/api/v1/books" to a server URL, keeping any base path.
  func appendingAPIPath(_ path: String, query: [URLQueryItem] = []) -> URL {
    var components = URLComponents(url: self, resolvingAgainstBaseURL: false)!
    var base = components.path
    while base.hasSuffix("/") { base.removeLast() }
    components.path = base + path
    if !query.isEmpty { components.queryItems = query }
    return components.url!
  }
}

enum Hashing {
  static func md5Hex(_ data: Data) -> String {
    Insecure.MD5.hash(data: data).map { String(format: "%02x", $0) }.joined()
  }

  /// KOReader's "partial MD5" document fingerprint.
  static func koreaderDigest(of url: URL) -> String? {
    guard let handle = try? FileHandle(forReadingFrom: url) else { return nil }
    defer { try? handle.close() }
    var md5 = Insecure.MD5()
    for i in -1...10 {
      let offset: UInt64 = i < 0 ? 0 : UInt64(1024) << UInt64(2 * i)
      do {
        try handle.seek(toOffset: offset)
      } catch {
        break
      }
      let sample = handle.readData(ofLength: 1024)
      if sample.isEmpty { break }
      md5.update(data: sample)
    }
    return md5.finalize().map { String(format: "%02x", $0) }.joined()
  }
}
