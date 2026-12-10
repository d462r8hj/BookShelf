import SwiftUI

/// "Kataloge": every server's catalog.
struct BrowseView: View {
  @EnvironmentObject private var servers: ServerStore
  @State private var showsSettings = false

  var body: some View {
    NavigationView {
      Group {
        if servers.servers.isEmpty {
          VStack {
            EmptyStateView(symbol: "server.rack", title: String(localized: "Kein Server"), message: String(localized: "Füge in den Einstellungen einen Server hinzu."))
            Button("Einstellungen öffnen") { showsSettings = true }.prominentButton()
          }
        } else if servers.servers.count == 1, let server = servers.servers.first {
          CatalogView(ref: nil, serverID: server.id, title: server.displayName)
        } else {
          List(servers.servers) { server in
            NavigationLink(destination: CatalogView(ref: nil, serverID: server.id, title: server.displayName)) {
              Label {
                VStack(alignment: .leading) {
                  Text(server.displayName)
                  Text(server.kind.title).font(.caption).foregroundColor(.secondary)
                }
              } icon: {
                Image(systemName: server.kind.symbol)
              }
            }
          }
          .navigationTitle("Kataloge")
        }
      }
      .sheet(isPresented: $showsSettings) { SettingsView().environmentObject(servers) }
    }
    .navigationViewStyle(.stack)
  }
}

/// One page of a server's catalog: folders and books.
struct CatalogView: View {
  let ref: CatalogRef?
  let serverID: UUID
  let title: String

  @EnvironmentObject private var servers: ServerStore
  @State private var folders: [CatalogFolder] = []
  @State private var books: [Book] = []
  @State private var next: CatalogRef?
  @State private var pageTitle: String?
  @State private var loading = false
  @State private var error: String?
  @State private var loaded = false

  init(ref: CatalogRef) {
    self.ref = ref
    self.serverID = ref.serverID
    self.title = ref.title
  }

  init(ref: CatalogRef?, serverID: UUID, title: String) {
    self.ref = ref
    self.serverID = serverID
    self.title = title
  }

  private var foldersHaveCovers: Bool { folders.contains { $0.coverURL != nil } }

  var body: some View {
    ScrollView {
      LazyVStack(alignment: .leading, spacing: 0) {
        if foldersHaveCovers {
          LazyVGrid(columns: [GridItem(.adaptive(minimum: 98, maximum: 150), spacing: 18, alignment: .top)], spacing: 22) {
            ForEach(folders) { folder in
              NavigationLink(destination: CatalogView(ref: folder.ref)) {
                FolderCard(folder: folder)
              }
              .buttonStyle(.plain)
            }
          }
          .padding()
        } else if !folders.isEmpty {
          VStack(spacing: 0) {
            ForEach(folders) { folder in
              NavigationLink(destination: CatalogView(ref: folder.ref)) {
                HStack(spacing: 14) {
                  Image(systemName: folder.symbol ?? "folder")
                    .font(.system(size: 18))
                    .foregroundColor(.accentColor)
                    .frame(width: 28)
                  VStack(alignment: .leading, spacing: 2) {
                    Text(folder.title).foregroundColor(.primary)
                    if let subtitle = folder.subtitle {
                      Text(subtitle).font(.caption).foregroundColor(.secondary).lineLimit(2)
                    }
                  }
                  Spacer()
                  Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundColor(.secondary.opacity(0.6))
                }
                .padding(.vertical, 12)
                .padding(.horizontal)
                .contentShape(Rectangle())
              }
              .buttonStyle(.plain)
              Divider().padding(.leading, 58)
            }
          }
        }

        if !books.isEmpty {
          LazyVGrid(columns: [GridItem(.adaptive(minimum: 98, maximum: 150), spacing: 18, alignment: .bottom)], spacing: 22) {
            ForEach(books) { book in
              BookCard(book: book, coverHeight: 150, showsTitle: true)
            }
          }
          .padding()
        }

        if next != nil {
          ProgressView()
            .frame(maxWidth: .infinity)
            .padding()
            .onAppear { Task { await loadMore() } }
        }

        if let error {
          EmptyStateView(symbol: "wifi.exclamationmark", title: String(localized: "Laden fehlgeschlagen"), message: error)
          Button("Erneut versuchen") { Task { await reload() } }
            .secondaryButton()
            .frame(maxWidth: .infinity)
        } else if loaded, folders.isEmpty, books.isEmpty {
          EmptyStateView(symbol: "tray", title: String(localized: "Hier ist nichts"))
        }
      }
    }
    .overlay {
      if loading && !loaded { ProgressView() }
    }
    .navigationTitle(pageTitle ?? title)
    .navigationBarTitleDisplayMode(ref == nil ? .large : .inline)
    .refreshable { await reload() }
    .task {
      if !loaded { await reload() }
    }
  }

  private func reload() async {
    guard let client = servers.client(for: serverID) else { return }
    loading = true
    defer { loading = false }
    do {
      let page = try await client.catalog(ref)
      folders = page.folders
      books = page.books
      next = page.next
      if ref == nil { pageTitle = page.title }
      error = nil
      for book in page.books { LibraryStore.shared.refresh(book) }
    } catch {
      if (error as? URLError)?.code == .cancelled || error is CancellationError { return }
      self.error = error.localizedDescription
    }
    loaded = true
  }

  private func loadMore() async {
    guard let next, let client = servers.client(for: serverID), !loading else { return }
    loading = true
    defer { loading = false }
    do {
      let page = try await client.catalog(next)
      let known = Set(books.map(\.id))
      books += page.books.filter { !known.contains($0.id) }
      folders += page.folders
      self.next = page.next
    } catch {
      self.next = nil
    }
  }
}

struct FolderCard: View {
  let folder: CatalogFolder

  var body: some View {
    VStack(alignment: .leading, spacing: 6) {
      ZStack(alignment: .bottom) {
        // Stacked look for series and collections.
        RoundedRectangle(cornerRadius: 4).fill(Color.secondary.opacity(0.18)).padding(.horizontal, 10).offset(y: -8)
        RoundedRectangle(cornerRadius: 4).fill(Color.secondary.opacity(0.28)).padding(.horizontal, 5).offset(y: -4)
        RemoteImage(url: folder.coverURL, maxPixel: 400) {
          GeneratedCover(title: folder.title)
        }
        .clipShape(RoundedRectangle(cornerRadius: 4, style: .continuous))
        .shadow(color: .black.opacity(0.2), radius: 3, y: 2)
      }
      .frame(height: 150, alignment: .bottom)
      Text(folder.title).font(.footnote.weight(.semibold)).lineLimit(2).foregroundColor(.primary)
      if let subtitle = folder.subtitle {
        Text(subtitle).font(.caption).foregroundColor(.secondary)
      }
    }
  }
}
