import SwiftUI

/// "Jetzt lesen": the current book, recently read books and what is new on each server.
struct HomeView: View {
  @EnvironmentObject private var app: AppState
  @EnvironmentObject private var servers: ServerStore
  @ObservedObject private var library = LibraryStore.shared
  @State private var shelves: [UUID: [Shelf]] = [:]
  @State private var errors: [UUID: String] = [:]
  @State private var showsSettings = false

  var body: some View {
    NavigationView {
      ScrollView {
        VStack(alignment: .leading, spacing: 28) {
          if servers.servers.isEmpty {
            welcome
          } else {
            if let current = library.currentlyReading.first {
              CurrentBookCard(entry: current)
                .padding(.horizontal)
            }
            let recent = Array(library.currentlyReading.dropFirst().prefix(20)).map(\.book)
            if !recent.isEmpty {
              ShelfRow(title: String(localized: "Zuletzt gelesen"), books: recent, opensReader: true)
            }
            ForEach(servers.servers) { server in
              ForEach(shelves[server.id] ?? []) { shelf in
                ShelfRow(title: servers.servers.count > 1 ? "\(shelf.title) · \(server.displayName)" : shelf.title, books: shelf.books, more: shelf.more)
              }
              if let error = errors[server.id] {
                Label("\(server.displayName): \(error)", systemImage: "wifi.exclamationmark")
                  .font(.footnote)
                  .foregroundColor(.secondary)
                  .padding(.horizontal)
              }
            }
          }
        }
        .padding(.vertical)
      }
      .navigationTitle("Jetzt lesen")
      .toolbar {
        ToolbarItem(placement: .navigationBarTrailing) {
          Button {
            showsSettings = true
          } label: {
            Image(systemName: "gearshape")
          }
          .accessibilityLabel("Einstellungen")
        }
      }
      .refreshable { await load() }
      .task(id: servers.servers.map(\.id)) { await load() }
      .sheet(isPresented: $showsSettings) {
        SettingsView().environmentObject(servers)
      }
    }
    .navigationViewStyle(.stack)
  }

  private var welcome: some View {
    VStack(spacing: 18) {
      Image(systemName: "books.vertical.fill")
        .font(.system(size: 56))
        .foregroundColor(.accentColor)
        .padding(.top, 40)
      Text("Willkommen bei BookShelf").font(.title2.weight(.bold))
      Text("Verbinde einen Komga-, Calibre-Web- oder OPDS-Server, um deine Bücher zu lesen.")
        .multilineTextAlignment(.center)
        .foregroundColor(.secondary)
      Button {
        showsSettings = true
      } label: {
        Label("Server hinzufügen", systemImage: "plus").padding(.horizontal, 8)
      }
      .prominentButton()
      .controlSize(.large)
    }
    .padding(32)
    .frame(maxWidth: .infinity)
  }

  private func load() async {
    await withTaskGroup(of: (UUID, Result<[Shelf], Error>).self) { group in
      for server in servers.servers {
        guard let client = servers.client(for: server.id) else { continue }
        group.addTask { @MainActor in
          do {
            return (server.id, .success(try await client.homeShelves()))
          } catch {
            return (server.id, .failure(error))
          }
        }
      }
      for await (id, result) in group {
        switch result {
        case .success(let value):
          shelves[id] = value
          errors[id] = nil
          for book in value.flatMap(\.books) { library.refresh(book) }
        case .failure(let error):
          if (error as? URLError)?.code != .cancelled, !(error is CancellationError) {
            errors[id] = error.localizedDescription
          }
        }
      }
    }
  }
}

/// Large card for the book being read, as at the top of Apple Books.
struct CurrentBookCard: View {
  let entry: LibraryEntry
  @EnvironmentObject private var app: AppState

  var body: some View {
    Button {
      app.open(entry.book)
    } label: {
      HStack(alignment: .bottom, spacing: 16) {
        ShelfCover(book: entry.book, height: 170)
          .frame(width: 115)
        VStack(alignment: .leading, spacing: 6) {
          Text("AKTUELL").font(.caption2.weight(.bold)).foregroundColor(.secondary)
          Text(entry.book.title)
            .font(.system(.title3, design: .serif).weight(.semibold))
            .lineLimit(3)
          if !entry.book.authorLine.isEmpty {
            Text(entry.book.authorLine).font(.subheadline).foregroundColor(.secondary).lineLimit(1)
          }
          Spacer(minLength: 6)
          ProgressView(value: entry.progress)
          HStack {
            Text("\(Formatting.percent(entry.progress)) gelesen").font(.caption).foregroundColor(.secondary)
            Spacer()
            Text("Weiterlesen")
              .font(.footnote.weight(.semibold))
              .padding(.horizontal, 12)
              .padding(.vertical, 6)
              .foregroundColor(.white)
              .background(Color.accentColor, in: Capsule())
          }
        }
        .frame(maxHeight: 170, alignment: .top)
      }
      .padding(14)
      .glassPanel(cornerRadius: 22)
    }
    .buttonStyle(.plain)
    .contextMenu { BookMenuItems(book: entry.book) }
  }
}
