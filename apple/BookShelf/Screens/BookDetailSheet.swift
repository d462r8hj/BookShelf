import SwiftUI

/// Book page in the Apple Books style: big cover, actions, description, details.
struct BookDetailSheet: View {
  @State var book: Book
  @EnvironmentObject private var app: AppState
  @ObservedObject private var library = LibraryStore.shared
  @ObservedObject private var downloads = DownloadManager.shared
  @Environment(\.dismiss) private var dismiss
  @State private var expanded = false
  @State private var working = false

  private var entry: LibraryEntry? { library.entry(book.id) }
  private var finished: Bool { entry?.isFinished ?? book.serverFinished ?? false }
  private var progress: Double { entry?.progress ?? book.serverProgress ?? 0 }

  var body: some View {
    NavigationView {
      ScrollView {
        VStack(spacing: 22) {
          header
          actions
          if let summary = book.summary {
            VStack(alignment: .leading, spacing: 6) {
              Text("Beschreibung").font(.headline)
              Text(summary)
                .font(.subheadline)
                .lineLimit(expanded ? nil : 6)
                .fixedSize(horizontal: false, vertical: true)
              Button(expanded ? "Weniger" : "Mehr") { withAnimation { expanded.toggle() } }
                .font(.subheadline.weight(.semibold))
            }
            .frame(maxWidth: .infinity, alignment: .leading)
          }
          details
        }
        .padding()
        .frame(maxWidth: 640)
        .frame(maxWidth: .infinity)
      }
      .background(backdrop)
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button {
            dismiss()
          } label: {
            Image(systemName: "xmark")
          }
          .accessibilityLabel("Schließen")
        }
        ToolbarItem(placement: .navigationBarTrailing) {
          Menu {
            BookMenuItems(book: book)
          } label: {
            Image(systemName: "ellipsis")
          }
        }
      }
      .task {
        guard let client = ServerStore.shared.client(for: book.serverID) else { return }
        if let fresh = try? await client.reload(book) {
          book = fresh
          library.refresh(fresh)
        }
      }
    }
    .navigationViewStyle(.stack)
  }

  private var backdrop: some View {
    RemoteImage(url: DownloadManager.shared.localCover(for: book) ?? book.coverURL, contentMode: .fill, maxPixel: 200) { Color.clear }
      .blur(radius: 60)
      .opacity(0.35)
      .frame(height: 420)
      .frame(maxHeight: .infinity, alignment: .top)
      .clipped()
      .ignoresSafeArea()
  }

  private var header: some View {
    VStack(spacing: 14) {
      BookCover(book: book, maxPixel: 700, cornerRadius: 6)
        .frame(maxWidth: 190, maxHeight: 280)
        .shadow(color: .black.opacity(0.25), radius: 14, y: 8)
      VStack(spacing: 4) {
        Text(book.title)
          .font(.system(.title2, design: .serif).weight(.bold))
          .multilineTextAlignment(.center)
        if !book.authorLine.isEmpty {
          Text(book.authorLine).font(.headline).foregroundColor(.accentColor).multilineTextAlignment(.center)
        }
        if let series = book.seriesLine {
          Text(series).font(.subheadline).foregroundColor(.secondary)
        }
      }
    }
    .padding(.top, 8)
  }

  private var actions: some View {
    VStack(spacing: 10) {
      Button {
        app.open(book)
      } label: {
        Text(finished ? "Erneut lesen" : (progress > 0.001 ? "Weiterlesen · \(Formatting.percent(progress))" : (book.isComic ? "Ansehen" : "Lesen")))
          .font(.headline)
          .frame(maxWidth: .infinity, minHeight: 34)
      }
      .prominentButton()
      .controlSize(.large)
      .disabled(!book.isReadable)

      HStack(spacing: 10) {
        downloadButton
        Button {
          working = true
          Task {
            do {
              try await SyncService.shared.setFinished(!finished, for: book)
            } catch {
              app.message = error.localizedDescription
            }
            working = false
          }
        } label: {
          Label(finished ? "Ungelesen" : "Gelesen", systemImage: finished ? "arrow.uturn.backward" : "checkmark")
            .frame(maxWidth: .infinity, minHeight: 28)
        }
        .secondaryButton()
        .disabled(working)
      }
      if !book.isReadable {
        Text("Das Format \(book.format.displayName) kann diese App nicht öffnen.")
          .font(.footnote)
          .foregroundColor(.secondary)
      }
    }
  }

  @ViewBuilder private var downloadButton: some View {
    if let value = downloads.active[book.id] {
      Button {
        downloads.cancel(book)
      } label: {
        HStack {
          ProgressView(value: value).frame(width: 50)
          Text("Abbrechen")
        }
        .frame(maxWidth: .infinity, minHeight: 28)
      }
      .secondaryButton()
    } else if downloads.isDownloaded(book) {
      Button(role: .destructive) {
        downloads.delete(book)
      } label: {
        Label("Entfernen", systemImage: "trash").frame(maxWidth: .infinity, minHeight: 28)
      }
      .secondaryButton()
    } else {
      Button {
        downloads.download(book)
      } label: {
        Label("Laden", systemImage: "arrow.down.circle").frame(maxWidth: .infinity, minHeight: 28)
      }
      .secondaryButton()
      .disabled(!book.isReadable)
    }
  }

  private var details: some View {
    VStack(spacing: 0) {
      detailRow("Format", book.links.map(\.format.displayName).joined(separator: ", ").nilIfEmpty)
      if let pages = book.komga?.pageCount, pages > 0, book.komga?.profile != "EPUB" {
        detailRow("Seiten", "\(pages)")
      }
      detailRow("Größe", book.preferredLink?.size.flatMap { $0 > 0 ? Formatting.bytes($0) : nil })
      detailRow("Erschienen", Formatting.year(book.published))
      detailRow("Verlag", book.publisher)
      detailRow("Schlagwörter", book.tags.prefix(6).joined(separator: ", ").nilIfEmpty)
      detailRow("Server", ServerStore.shared.server(book.serverID)?.displayName)
      if downloads.isDownloaded(book) {
        detailRow("Offline", String(localized: "Geladen"))
      }
    }
    .padding(.horizontal, 14)
    .glassPanel(cornerRadius: 18)
  }

  @ViewBuilder private func detailRow(_ title: LocalizedStringKey, _ value: String?) -> some View {
    if let value {
      HStack(alignment: .top) {
        Text(title).foregroundColor(.secondary)
        Spacer(minLength: 16)
        Text(value).multilineTextAlignment(.trailing)
      }
      .font(.subheadline)
      .padding(.vertical, 10)
      Divider()
    }
  }
}
