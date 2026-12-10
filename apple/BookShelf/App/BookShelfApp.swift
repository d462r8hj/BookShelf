import SwiftUI

@main
struct BookShelfApp: App {
  @StateObject private var app = AppState.shared
  @StateObject private var servers = ServerStore.shared
  @Environment(\.scenePhase) private var scenePhase

  init() {
    #if DEBUG
      DebugSetup.run()
    #endif
  }

  var body: some Scene {
    WindowGroup {
      RootView()
        .environmentObject(app)
        .environmentObject(servers)
        .onChange(of: scenePhase) { phase in
          switch phase {
          case .active:
            Task { await SyncService.shared.flushPending() }
          case .background:
            LibraryStore.shared.saveNow()
          default:
            break
          }
        }
    }
  }
}

struct RootView: View {
  @EnvironmentObject private var app: AppState
  @EnvironmentObject private var servers: ServerStore
  @ObservedObject private var downloads = DownloadManager.shared
  @State private var tab = 0

  var body: some View {
    tabs
      .fullScreenCover(item: $app.reading) { book in
        ReaderView(book: book)
      }
      .sheet(item: $app.detail) { book in
        BookDetailSheet(book: book)
          .environmentObject(app)
      }
      .alert(
        "Hinweis",
        isPresented: Binding(get: { app.message != nil }, set: { if !$0 { app.message = nil } }),
        actions: { Button("OK") {} },
        message: { Text(app.message ?? "") }
      )
      .alert(
        "Download fehlgeschlagen",
        isPresented: Binding(get: { downloads.lastError != nil }, set: { if !$0 { downloads.lastError = nil } }),
        actions: { Button("OK") {} },
        message: { Text(downloads.lastError ?? "") }
      )
  }

  @ViewBuilder private var tabs: some View {
    let view = TabView(selection: $tab) {
      HomeView()
        .tabItem { Label("Jetzt lesen", systemImage: "book") }
        .tag(0)
      LibraryView()
        .tabItem { Label("Bibliothek", systemImage: "books.vertical") }
        .tag(1)
      BrowseView()
        .tabItem { Label("Kataloge", systemImage: "square.grid.2x2") }
        .tag(2)
      SearchView()
        .tabItem { Label("Suche", systemImage: "magnifyingglass") }
        .tag(3)
    }
    if #available(iOS 26.0, *) {
      view
        .tabBarMinimizeBehavior(.onScrollDown)
        .tabViewBottomAccessory {
          NowReadingAccessory()
        }
    } else {
      view
    }
  }
}

/// The book being read, above the tab bar (iOS 26), like Apple Books.
struct NowReadingAccessory: View {
  @ObservedObject private var library = LibraryStore.shared
  @EnvironmentObject private var app: AppState

  var body: some View {
    if let entry = library.currentlyReading.first {
      Button {
        app.open(entry.book)
      } label: {
        HStack(spacing: 10) {
          BookCover(book: entry.book, maxPixel: 120, cornerRadius: 2)
            .frame(width: 22, height: 32)
          VStack(alignment: .leading, spacing: 0) {
            Text(entry.book.title).font(.footnote.weight(.semibold)).lineLimit(1)
            Text(Formatting.percent(entry.progress)).font(.caption2).foregroundColor(.secondary)
          }
          Spacer(minLength: 0)
          Image(systemName: "book.fill").foregroundColor(.accentColor)
        }
        .padding(.horizontal, 14)
      }
      .buttonStyle(.plain)
    } else {
      HStack {
        Image(systemName: "book")
        Text("Kein Buch geöffnet").font(.footnote)
      }
      .foregroundColor(.secondary)
    }
  }
}
