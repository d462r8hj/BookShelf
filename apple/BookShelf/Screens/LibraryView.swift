import SwiftUI

struct LibraryView: View {
  enum Filter: String, CaseIterable, Identifiable {
    case all = "Alle"
    case reading = "Begonnen"
    case finished = "Gelesen"
    case downloaded = "Geladen"
    var id: String { rawValue }
  }

  enum Sort: String, CaseIterable, Identifiable {
    case recent = "Zuletzt"
    case title = "Titel"
    case author = "Autor"
    var id: String { rawValue }
  }

  @EnvironmentObject private var servers: ServerStore
  @ObservedObject private var library = LibraryStore.shared
  @ObservedObject private var downloads = DownloadManager.shared
  @AppStorage("library.filter") private var filter = Filter.all
  @AppStorage("library.sort") private var sort = Sort.recent
  @AppStorage("library.server") private var serverFilter = ""

  private var entries: [LibraryEntry] {
    var result = library.sortedEntries.filter { servers.server($0.book.serverID) != nil }
    if let id = UUID(uuidString: serverFilter) { result = result.filter { $0.book.serverID == id } }
    switch filter {
    case .all: break
    case .reading: result = result.filter(\.isStarted)
    case .finished: result = result.filter(\.isFinished)
    case .downloaded: result = result.filter { downloads.isDownloaded($0.book) || downloads.active[$0.id] != nil }
    }
    switch sort {
    case .recent: break
    case .title: result.sort { $0.book.title.localizedStandardCompare($1.book.title) == .orderedAscending }
    case .author: result.sort { $0.book.authorLine.localizedStandardCompare($1.book.authorLine) == .orderedAscending }
    }
    return result
  }

  var body: some View {
    NavigationView {
      ScrollView {
        Picker("Filter", selection: $filter) {
          ForEach(Filter.allCases) { Text(LocalizedStringKey($0.rawValue)).tag($0) }
        }
        .pickerStyle(.segmented)
        .padding(.horizontal)

        if entries.isEmpty {
          EmptyStateView(
            symbol: "books.vertical",
            title: filter == .all ? String(localized: "Noch keine Bücher") : String(localized: "Keine Bücher"),
            message: filter == .all
              ? String(localized: "Bücher, die du öffnest, lädst oder hinzufügst, erscheinen hier. Unter „Kataloge“ findest du alle Bücher deiner Server.")
              : nil
          )
          .padding(.top, 40)
        } else {
          LazyVGrid(columns: [GridItem(.adaptive(minimum: 98, maximum: 150), spacing: 18, alignment: .bottom)], spacing: 22) {
            ForEach(entries) { entry in
              BookCard(book: entry.book, coverHeight: 150, showsTitle: true, opensReader: true)
            }
          }
          .padding()
        }
      }
      .navigationTitle("Bibliothek")
      .toolbar {
        ToolbarItem(placement: .navigationBarTrailing) {
          Menu {
            Picker("Sortieren", selection: $sort) {
              ForEach(Sort.allCases) { Text(LocalizedStringKey($0.rawValue)).tag($0) }
            }
            if servers.servers.count > 1 {
              Picker("Server", selection: $serverFilter) {
                Text("Alle Server").tag("")
                ForEach(servers.servers) { Text($0.displayName).tag($0.id.uuidString) }
              }
            }
          } label: {
            Image(systemName: "line.3.horizontal.decrease.circle")
          }
        }
      }
    }
    .navigationViewStyle(.stack)
  }
}
