import SwiftUI

struct SearchView: View {
  @EnvironmentObject private var servers: ServerStore
  @ObservedObject private var library = LibraryStore.shared
  @State private var query = ""
  @State private var results: [UUID: [Book]] = [:]
  @State private var errors: [UUID: String] = [:]
  @State private var searching = false

  private var localMatches: [Book] {
    let term = query.trimmingCharacters(in: .whitespaces)
    guard term.count >= 2 else { return [] }
    return library.sortedEntries.map(\.book).filter {
      $0.title.localizedCaseInsensitiveContains(term) || $0.authorLine.localizedCaseInsensitiveContains(term)
        || ($0.series?.localizedCaseInsensitiveContains(term) ?? false)
    }
  }

  var body: some View {
    NavigationView {
      List {
        if query.trimmingCharacters(in: .whitespaces).isEmpty {
          Section {
            Text("Suche nach Titel, Autor oder Serie in deiner Bibliothek und auf allen Servern.")
              .font(.subheadline)
              .foregroundColor(.secondary)
          }
        } else {
          if !localMatches.isEmpty {
            Section("In deiner Bibliothek") {
              ForEach(localMatches) { SearchRow(book: $0) }
            }
          }
          ForEach(servers.servers) { server in
            if let books = results[server.id], !books.isEmpty {
              Section(server.displayName) {
                ForEach(books) { SearchRow(book: $0) }
              }
            } else if let error = errors[server.id] {
              Section(server.displayName) {
                Label(error, systemImage: "exclamationmark.triangle").font(.footnote).foregroundColor(.secondary)
              }
            }
          }
          if !searching && results.values.allSatisfy(\.isEmpty) && localMatches.isEmpty && errors.isEmpty {
            Text("Keine Treffer").foregroundColor(.secondary)
          }
        }
      }
      .listStyle(.insetGrouped)
      .overlay { if searching { ProgressView() } }
      .navigationTitle("Suche")
      .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Titel, Autor, Serie")
      .disableAutocorrection(true)
      .task(id: query) { await search() }
    }
    .navigationViewStyle(.stack)
  }

  private func search() async {
    let term = query.trimmingCharacters(in: .whitespaces)
    guard term.count >= 2 else {
      results = [:]
      errors = [:]
      return
    }
    try? await Task.sleep(nanoseconds: 450_000_000)
    guard !Task.isCancelled else { return }
    searching = true
    defer { searching = false }
    var found: [UUID: [Book]] = [:]
    var failed: [UUID: String] = [:]
    await withTaskGroup(of: (UUID, Result<[Book], Error>).self) { group in
      for server in servers.servers {
        guard let client = servers.client(for: server.id) else { continue }
        group.addTask { @MainActor in
          do { return (server.id, .success(try await client.search(term))) } catch { return (server.id, .failure(error)) }
        }
      }
      for await (id, result) in group {
        switch result {
        case .success(let books): found[id] = books
        case .failure(let error):
          if !(error is CancellationError), (error as? URLError)?.code != .cancelled { failed[id] = error.localizedDescription }
        }
      }
    }
    guard !Task.isCancelled else { return }
    results = found
    errors = failed
  }
}

struct SearchRow: View {
  let book: Book
  @EnvironmentObject private var app: AppState

  var body: some View {
    Button {
      app.detail = book
    } label: {
      HStack(spacing: 12) {
        BookCover(book: book, maxPixel: 160, cornerRadius: 3)
          .frame(width: 44, height: 64)
        VStack(alignment: .leading, spacing: 2) {
          Text(book.title).font(.subheadline.weight(.semibold)).foregroundColor(.primary).lineLimit(2)
          if !book.authorLine.isEmpty {
            Text(book.authorLine).font(.caption).foregroundColor(.secondary).lineLimit(1)
          }
          HStack(spacing: 6) {
            Text(book.format.displayName)
            if let series = book.seriesLine { Text(series).lineLimit(1) }
          }
          .font(.caption2)
          .foregroundColor(.secondary)
        }
        Spacer(minLength: 0)
        BookStatusLine(book: book)
      }
    }
    .contextMenu { BookMenuItems(book: book) }
  }
}
