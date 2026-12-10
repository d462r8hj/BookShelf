import SwiftUI

/// App-wide presentation state: the open reader and the detail sheet.
@MainActor
final class AppState: ObservableObject {
  static let shared = AppState()
  @Published var reading: Book?
  @Published var detail: Book?
  @Published var message: String?

  func open(_ book: Book) {
    guard book.isReadable else {
      message = String(localized: "Das Format \(book.format.displayName) wird nicht unterstützt.")
      return
    }
    detail = nil
    reading = book
  }
}

struct BookStatusLine: View {
  let book: Book
  @ObservedObject private var library = LibraryStore.shared
  @ObservedObject private var downloads = DownloadManager.shared

  var body: some View {
    let entry = library.entry(book.id)
    let progress = entry?.progress ?? (book.serverFinished == true ? 1 : book.serverProgress ?? 0)
    HStack(spacing: 4) {
      if let value = downloads.active[book.id] {
        ProgressView(value: value).frame(width: 34)
      } else if progress >= 0.999 || book.serverFinished == true {
        Text("GELESEN").foregroundColor(.secondary)
      } else if progress > 0.001 {
        Text(Formatting.percent(progress))
      } else if entry?.lastOpened == nil {
        Text("NEU").foregroundColor(.accentColor)
      }
      if downloads.isDownloaded(book) {
        Image(systemName: "arrow.down.circle.fill").foregroundColor(.secondary)
      }
    }
    .font(.caption2.weight(.semibold))
    .monospacedDigit()
  }
}

/// Grid item: cover, status and the "…" menu.
struct BookCard: View {
  let book: Book
  var coverHeight: CGFloat = 180
  var showsTitle = false
  var opensReader = false

  @EnvironmentObject private var app: AppState

  var body: some View {
    VStack(alignment: .leading, spacing: 6) {
      Button {
        if opensReader { app.open(book) } else { app.detail = book }
      } label: {
        ShelfCover(book: book, height: coverHeight)
      }
      .buttonStyle(.plain)
      .contextMenu { BookMenuItems(book: book) }

      if showsTitle {
        VStack(alignment: .leading, spacing: 1) {
          Text(book.title).font(.footnote.weight(.semibold)).lineLimit(2)
          if !book.authorLine.isEmpty {
            Text(book.authorLine).font(.caption).foregroundColor(.secondary).lineLimit(1)
          }
        }
      }
      HStack {
        BookStatusLine(book: book)
        Spacer(minLength: 0)
        Menu {
          BookMenuItems(book: book)
        } label: {
          Image(systemName: "ellipsis")
            .font(.footnote.weight(.semibold))
            .foregroundColor(.secondary)
            .frame(width: 28, height: 20)
            .contentShape(Rectangle())
        }
      }
    }
  }
}

struct BookMenuItems: View {
  let book: Book
  @ObservedObject private var library = LibraryStore.shared
  @ObservedObject private var downloads = DownloadManager.shared
  @EnvironmentObject private var app: AppState

  var body: some View {
    Button {
      app.open(book)
    } label: {
      Label(library.entry(book.id)?.isStarted == true ? "Weiterlesen" : "Lesen", systemImage: "book")
    }
    Button {
      app.detail = book
    } label: {
      Label("Details", systemImage: "info.circle")
    }
    if downloads.isDownloaded(book) {
      Button(role: .destructive) {
        downloads.delete(book)
      } label: {
        Label("Download entfernen", systemImage: "trash")
      }
    } else if downloads.active[book.id] != nil {
      Button {
        downloads.cancel(book)
      } label: {
        Label("Download abbrechen", systemImage: "xmark.circle")
      }
    } else if book.isReadable {
      Button {
        downloads.download(book)
      } label: {
        Label("Laden", systemImage: "arrow.down.circle")
      }
    }
    let finished = library.entry(book.id)?.isFinished ?? book.serverFinished ?? false
    Button {
      Task {
        do {
          try await SyncService.shared.setFinished(!finished, for: book)
        } catch {
          app.message = error.localizedDescription
        }
      }
    } label: {
      Label(finished ? "Als ungelesen markieren" : "Als gelesen markieren", systemImage: finished ? "circle" : "checkmark.circle")
    }
    if library.contains(book) {
      Button(role: .destructive) {
        downloads.delete(book)
        library.remove(book.id)
      } label: {
        Label("Aus Bibliothek entfernen", systemImage: "minus.circle")
      }
    } else {
      Button {
        library.add(book)
      } label: {
        Label("Zur Bibliothek hinzufügen", systemImage: "plus.circle")
      }
    }
  }
}

/// A horizontal shelf of books with a heading.
struct ShelfRow: View {
  let title: String
  let books: [Book]
  var coverHeight: CGFloat = 170
  var opensReader = false
  var more: CatalogRef?

  var body: some View {
    VStack(alignment: .leading, spacing: 10) {
      HStack(alignment: .firstTextBaseline) {
        if let more {
          NavigationLink(destination: CatalogView(ref: more)) {
            HStack(spacing: 4) {
              Text(title)
              Image(systemName: "chevron.right").font(.subheadline.weight(.bold)).foregroundColor(.secondary)
            }
          }
          .buttonStyle(.plain)
        } else {
          Text(title)
        }
        Spacer()
      }
      .font(.title3.weight(.bold))
      .padding(.horizontal)

      ScrollView(.horizontal, showsIndicators: false) {
        LazyHStack(alignment: .bottom, spacing: 16) {
          ForEach(books) { book in
            BookCard(book: book, coverHeight: coverHeight, opensReader: opensReader)
              .frame(width: coverHeight * 0.68)
          }
        }
        .padding(.horizontal)
        .padding(.vertical, 4)
      }
    }
  }
}

enum Formatting {
  /// "34 %" in German, "34%" in English: follows the app's language.
  static func percent(_ value: Double) -> String {
    let formatter = NumberFormatter()
    formatter.numberStyle = .percent
    formatter.maximumFractionDigits = 0
    formatter.roundingMode = .down
    formatter.locale = Locale(identifier: Bundle.main.preferredLocalizations.first ?? "en")
    return formatter.string(from: NSNumber(value: value)) ?? "\(Int((value * 100).rounded(.down)))%"
  }

  static func bytes(_ value: Int64) -> String {
    let formatter = ByteCountFormatter()
    formatter.countStyle = .file
    formatter.allowsNonnumericFormatting = false
    return formatter.string(fromByteCount: value)
  }

  static func year(_ date: String?) -> String? {
    guard let date, date.count >= 4 else { return nil }
    return String(date.prefix(4))
  }
}

struct EmptyStateView: View {
  let symbol: String
  let title: String
  var message: String?

  var body: some View {
    VStack(spacing: 10) {
      Image(systemName: symbol).font(.system(size: 44)).foregroundColor(.secondary)
      Text(title).font(.headline)
      if let message {
        Text(message).font(.subheadline).foregroundColor(.secondary).multilineTextAlignment(.center)
      }
    }
    .padding(32)
    .frame(maxWidth: .infinity)
  }
}
