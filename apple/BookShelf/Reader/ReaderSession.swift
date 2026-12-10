import PDFKit
import ReadiumShared
import ReadiumStreamer
import SwiftUI
import UIKit

struct TOCItem: Identifiable {
  let id = UUID()
  var title: String
  var level: Int
  var link: ReadiumShared.Link?
  var page: Int?
}

/// What the reader UI asks the format-specific controller to do.
@MainActor
protocol ReaderControlling: AnyObject {
  func go(to item: TOCItem)
  func go(toProgress progress: Double)
  func goForward()
  func goBackward()
}

/// Reader themes, modelled on Apple Books.
enum ReaderTheme: String, CaseIterable, Identifiable {
  case original, paper, quiet, night

  var id: String { rawValue }

  var title: String {
    switch self {
    case .original: return String(localized: "Original")
    case .paper: return String(localized: "Papier")
    case .quiet: return String(localized: "Ruhig")
    case .night: return String(localized: "Nacht")
    }
  }

  var background: UIColor {
    switch self {
    case .original: return .white
    case .paper: return UIColor(red: 0.97, green: 0.94, blue: 0.88, alpha: 1)
    case .quiet: return UIColor(red: 0.29, green: 0.29, blue: 0.30, alpha: 1)
    case .night: return .black
    }
  }

  var text: UIColor {
    switch self {
    case .original: return .black
    case .paper: return UIColor(red: 0.25, green: 0.19, blue: 0.13, alpha: 1)
    case .quiet: return UIColor(red: 0.91, green: 0.89, blue: 0.84, alpha: 1)
    case .night: return UIColor(white: 0.84, alpha: 1)
    }
  }

  var isDark: Bool { self == .quiet || self == .night }

  var hexBackground: String { background.hexString }
  var hexText: String { text.hexString }
}

extension UIColor {
  var hexString: String {
    var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
    getRed(&r, green: &g, blue: &b, alpha: &a)
    return String(format: "#%02X%02X%02X", Int(r * 255), Int(g * 255), Int(b * 255))
  }
}

enum ReaderFont: String, CaseIterable, Identifiable {
  case original = ""
  case georgia = "Georgia"
  case palatino = "Palatino"
  case iowan = "Iowan Old Style"
  case charter = "Charter"
  case athelas = "Athelas"
  case avenir = "Avenir Next"
  case helvetica = "Helvetica Neue"

  var id: String { rawValue }
  var title: String { self == .original ? String(localized: "Original") : rawValue }
}

/// Reader settings, kept across books.
@MainActor
final class ReaderSettings: ObservableObject {
  static let shared = ReaderSettings()

  @AppStorage("reader.theme") var themeRaw = ReaderTheme.original.rawValue { willSet { objectWillChange.send() } }
  @AppStorage("reader.fontSize") var fontSize = 1.0 { willSet { objectWillChange.send() } }
  @AppStorage("reader.font") var fontRaw = "" { willSet { objectWillChange.send() } }
  @AppStorage("reader.scroll") var scroll = false { willSet { objectWillChange.send() } }
  @AppStorage("reader.lineHeight") var lineHeight = 0.0 { willSet { objectWillChange.send() } }
  @AppStorage("reader.justify") var justify = false { willSet { objectWillChange.send() } }

  var theme: ReaderTheme {
    get { ReaderTheme(rawValue: themeRaw) ?? .original }
    set { themeRaw = newValue.rawValue }
  }

  var font: ReaderFont {
    get { ReaderFont(rawValue: fontRaw) ?? .original }
    set { fontRaw = newValue.rawValue }
  }
}

@MainActor
final class ReaderSession: ObservableObject {
  enum Content {
    case epub(Publication, ReadingPosition?)
    case pdf(URL, ReadingPosition?)
    case comic(PageSource, ReadingPosition?, rightToLeft: Bool)
  }

  enum Phase {
    case loading(String, Double?)
    case ready(Content)
    case failed(String)
  }

  let book: Book
  @Published var phase: Phase = .loading(String(localized: "Wird geöffnet …"), nil)
  @Published var chromeVisible = true
  @Published var progress: Double = 0
  @Published var pageLabel = ""
  @Published var chapterTitle: String?
  @Published var toc: [TOCItem] = []
  @Published var isEPUB = false

  weak var controller: ReaderControlling?
  private(set) var localFile: URL?

  init(book: Book) {
    self.book = book
    if let entry = LibraryStore.shared.entry(book.id) {
      progress = entry.progress
    }
  }

  func load() async {
    LibraryStore.shared.markOpened(book)
    var book = book
    if let client = ServerStore.shared.client(for: book.serverID),
      let fresh = await withTimeout(seconds: 4, { try? await client.reload(book) }) ?? nil
    {
      book = fresh
      LibraryStore.shared.refresh(fresh)
    }

    do {
      // Komga comics stream page by page unless the file is already here.
      if book.komga?.isDivina == true, DownloadManager.shared.localFile(for: book) == nil,
        let requests = ServerStore.shared.client(for: book.serverID)?.pageRequests(for: book)
      {
        phase = .loading(String(localized: "Seiten werden geladen …"), nil)
        let position = await SyncService.shared.startPosition(for: book, localFile: nil)
        phase = .ready(.comic(RemotePageSource(requests: requests), position, rightToLeft: book.komga?.rightToLeft ?? false))
        return
      }

      let file = try await DownloadManager.shared.ensureLocal(book) { [weak self] value in
        self?.phase = .loading(String(localized: "Buch wird geladen …"), value)
      }
      localFile = file
      let position = await SyncService.shared.startPosition(for: book, localFile: file)

      switch file.pathExtension.lowercased() {
      case "pdf":
        phase = .ready(.pdf(file, position))
      case "cbz", "zip":
        phase = .loading(String(localized: "Comic wird geöffnet …"), nil)
        let source = try await ArchivePageSource.open(file)
        phase = .ready(.comic(source, position, rightToLeft: book.komga?.rightToLeft ?? false))
      default:
        phase = .loading(book.format.needsConversion ? String(localized: "Buch wird umgewandelt …") : String(localized: "Buch wird geöffnet …"), nil)
        let epub = try await Conversion.epub(for: file)
        let publication = try await Self.openPublication(epub)
        isEPUB = true
        phase = .ready(.epub(publication, position))
      }
    } catch {
      phase = .failed(error.localizedDescription)
    }
  }

  private static func openPublication(_ url: URL) async throws -> Publication {
    let httpClient = DefaultHTTPClient()
    let assetRetriever = AssetRetriever(httpClient: httpClient)
    let opener = PublicationOpener(
      parser: DefaultPublicationParser(httpClient: httpClient, assetRetriever: assetRetriever, pdfFactory: DefaultPDFDocumentFactory())
    )
    guard let fileURL = FileURL(url: url) else { throw AppError(String(localized: "Ungültiger Dateipfad.")) }
    switch await assetRetriever.retrieve(url: fileURL) {
    case .failure(let error):
      throw AppError(String(localized: "Die Datei konnte nicht gelesen werden (\(error.localizedDescription))."))
    case .success(let asset):
      switch await opener.open(asset: asset, allowUserInteraction: false) {
      case .failure(let error):
        throw AppError(String(localized: "Das Buch konnte nicht geöffnet werden (\(error.localizedDescription))."))
      case .success(let publication):
        if publication.isRestricted { throw AppError(String(localized: "Das Buch ist geschützt (DRM).")) }
        return publication
      }
    }
  }

  /// Called by the readers whenever the visible position changes.
  func positionChanged(_ position: ReadingPosition, label: String, chapter: String?) {
    progress = position.progress
    pageLabel = label
    chapterTitle = chapter
    SyncService.shared.positionChanged(position, for: book, localFile: localFile)
  }

  func toggleChrome() {
    withAnimation(.easeInOut(duration: 0.2)) { chromeVisible.toggle() }
  }

  func close() {
    SyncService.shared.pushNow(book.id, localFile: localFile)
  }
}
