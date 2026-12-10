import Foundation

// MARK: - Servers

enum ServerKind: String, Codable, CaseIterable, Identifiable {
  case komga
  case calibreWeb
  case opds

  var id: String { rawValue }

  var title: String {
    switch self {
    case .komga: return "Komga"
    case .calibreWeb: return "Calibre-Web"
    case .opds: return String(localized: "OPDS-Katalog")
    }
  }

  var symbol: String {
    switch self {
    case .komga: return "books.vertical"
    case .calibreWeb: return "book.closed"
    case .opds: return "antenna.radiowaves.left.and.right"
    }
  }

  var urlPlaceholder: String {
    switch self {
    case .komga: return "https://komga.example.com"
    case .calibreWeb: return "https://calibre.example.com"
    case .opds: return "https://example.com/opds"
    }
  }
}

struct ServerConfig: Codable, Identifiable, Hashable {
  var id = UUID()
  var kind: ServerKind
  var name: String
  var baseURL: URL
  var username: String
  /// Komga only: the secret is an API key instead of a password.
  var usesAPIKey = false
  /// Optional KOReader sync server (e.g. Calibre-Web-Automated) for reading progress.
  var kosyncURL: URL?
  var kosyncUser: String?

  var displayName: String {
    if !name.trimmingCharacters(in: .whitespaces).isEmpty { return name }
    var host = baseURL.host ?? baseURL.absoluteString
    if let port = baseURL.port { host += ":\(port)" }
    return host
  }
}

// MARK: - Books

enum BookFormat: String, Codable, CaseIterable {
  case epub, kepub, azw3, mobi, azw, pdf, cbz, cbr, cb7, fb2, txt, unknown

  init(fileExtension: String) {
    switch fileExtension.lowercased() {
    case "epub": self = .epub
    case "kepub": self = .kepub
    case "azw3", "kf8": self = .azw3
    case "mobi", "prc": self = .mobi
    case "azw": self = .azw
    case "pdf": self = .pdf
    case "cbz", "zip": self = .cbz
    case "cbr", "rar": self = .cbr
    case "cb7", "7z": self = .cb7
    case "fb2": self = .fb2
    case "txt": self = .txt
    default: self = .unknown
    }
  }

  init(mimeType: String, title: String? = nil) {
    let mime = mimeType.lowercased().components(separatedBy: ";").first?.trimmingCharacters(in: .whitespaces) ?? ""
    switch mime {
    case "application/epub+zip": self = .epub
    case "application/kepub+zip": self = .kepub
    case "application/x-mobi8-ebook", "application/vnd.amazon.mobi8-ebook": self = .azw3
    case "application/x-mobipocket-ebook", "application/x-mobi": self = .mobi
    case "application/vnd.amazon.ebook": self = .azw
    case "application/pdf": self = .pdf
    case "application/x-cbz", "application/vnd.comicbook+zip", "application/zip": self = .cbz
    case "application/x-cbr", "application/vnd.comicbook-rar", "application/x-rar-compressed", "application/x-rar": self = .cbr
    case "application/x-cb7", "application/x-7z-compressed": self = .cb7
    case "application/x-fictionbook+xml", "application/fb2+zip": self = .fb2
    case "text/plain": self = .txt
    default:
      self = BookFormat(fileExtension: title ?? "")
    }
  }

  var fileExtension: String { self == .unknown ? "bin" : rawValue }

  var displayName: String {
    switch self {
    case .unknown: return String(localized: "Datei")
    case .kepub: return "KEPUB"
    default: return rawValue.uppercased()
    }
  }

  var isComic: Bool { self == .cbz || self == .cbr || self == .cb7 }
  var needsConversion: Bool { self == .mobi || self == .azw3 || self == .azw }

  /// Formats the app can open; CBR and CB7 only through Komga's page streaming.
  var canOpenLocally: Bool {
    switch self {
    case .epub, .kepub, .azw3, .mobi, .azw, .pdf, .cbz, .txt: return true
    default: return false
    }
  }

  /// Order of preference when a server offers several formats.
  var rank: Int {
    switch self {
    case .epub: return 0
    case .kepub: return 1
    case .azw3: return 2
    case .mobi: return 3
    case .azw: return 4
    case .pdf: return 5
    case .cbz: return 6
    case .txt: return 7
    case .cbr: return 8
    case .cb7: return 9
    case .fb2: return 10
    case .unknown: return 11
    }
  }
}

struct BookLink: Codable, Hashable {
  var format: BookFormat
  var url: URL
  var size: Int64?
}

/// Komga-specific details of a book.
struct KomgaInfo: Codable, Hashable {
  var profile: String  // EPUB, PDF or DIVINA
  var pageCount: Int
  var mediaType: String
  var seriesID: String?
  var rightToLeft = false

  var isDivina: Bool { profile == "DIVINA" }
}

struct Book: Codable, Identifiable, Hashable {
  var serverID: UUID
  var remoteID: String
  var title: String
  var authors: [String] = []
  var series: String?
  var seriesIndex: String?
  var summary: String?
  var coverURL: URL?
  var links: [BookLink] = []
  var komga: KomgaInfo?
  var published: String?
  var publisher: String?
  var tags: [String] = []
  /// Progress as last reported by the server, 0...1.
  var serverProgress: Double?
  var serverFinished: Bool?

  var id: String { Self.makeID(serverID: serverID, remoteID: remoteID) }

  static func makeID(serverID: UUID, remoteID: String) -> String { "\(serverID.uuidString)|\(remoteID)" }

  var authorLine: String { authors.joined(separator: ", ") }

  var preferredLink: BookLink? {
    links.filter { $0.format.canOpenLocally || komga?.isDivina == true }.min { $0.format.rank < $1.format.rank }
      ?? links.min { $0.format.rank < $1.format.rank }
  }

  var format: BookFormat { preferredLink?.format ?? .unknown }

  var isComic: Bool { komga?.isDivina == true || format.isComic }

  /// Whether the app has a way to show this book.
  var isReadable: Bool {
    if komga?.isDivina == true { return true }
    return preferredLink?.format.canOpenLocally == true
  }

  var seriesLine: String? {
    guard let series else { return nil }
    if let seriesIndex, !seriesIndex.isEmpty { return String(localized: "\(series) · Band \(seriesIndex)") }
    return series
  }
}

// MARK: - Catalog

/// A place in a server's catalog. `path` is interpreted by the server's client.
struct CatalogRef: Codable, Hashable, Identifiable {
  var serverID: UUID
  var title: String
  var path: String
  var page = 0

  var id: String { "\(serverID.uuidString)|\(path)|\(page)" }

  func next() -> CatalogRef {
    var ref = self
    ref.page += 1
    return ref
  }
}

struct CatalogFolder: Identifiable, Hashable {
  var ref: CatalogRef
  var subtitle: String?
  var coverURL: URL?
  var symbol: String?

  var id: String { ref.id }
  var title: String { ref.title }
}

struct CatalogPage {
  var title: String
  var folders: [CatalogFolder] = []
  var books: [Book] = []
  var next: CatalogRef?
}

struct Shelf: Identifiable {
  var id: String
  var title: String
  var books: [Book]
  var more: CatalogRef?
}

// MARK: - Reading progress

/// A position inside a book as the reader reports it.
struct ReadingPosition: Codable, Hashable {
  /// 0...1 across the whole book.
  var progress: Double
  /// Readium locator JSON (EPUB).
  var locatorJSON: String?
  /// 1-based page (PDF, comics).
  var page: Int?
  var pageCount: Int?
  /// EPUB: href and progression inside the resource, and index of the resource.
  var href: String?
  var progression: Double?
  var resourceIndex: Int?
  var finished = false
}

/// Progress stored on a server.
struct RemoteProgress {
  var position: ReadingPosition
  var modified: Date
}

extension String {
  var nilIfEmpty: String? {
    let trimmed = trimmingCharacters(in: .whitespacesAndNewlines)
    return trimmed.isEmpty ? nil : trimmed
  }
}
