import SwiftUI

struct SettingsView: View {
  @EnvironmentObject private var servers: ServerStore
  @ObservedObject private var downloads = DownloadManager.shared
  @Environment(\.dismiss) private var dismiss
  @State private var editing: ServerConfig?
  @State private var adding = false
  @State private var usage: (downloads: Int64, cache: Int64)?
  @State private var confirmDeleteAll = false
  @State private var confirmRemove: ServerConfig?

  var body: some View {
    NavigationView {
      List {
        Section {
          ForEach(servers.servers) { server in
            Button {
              editing = server
            } label: {
              HStack(spacing: 12) {
                Image(systemName: server.kind.symbol)
                  .foregroundColor(.accentColor)
                  .frame(width: 26)
                VStack(alignment: .leading, spacing: 2) {
                  Text(server.displayName).foregroundColor(.primary)
                  Text("\(server.kind.title) · \(server.usesAPIKey ? "API-Schlüssel" : server.username)")
                    .font(.caption)
                    .foregroundColor(.secondary)
                }
                Spacer()
                Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundColor(.secondary.opacity(0.6))
              }
            }
            .swipeActions {
              Button("Entfernen", role: .destructive) { confirmRemove = server }
            }
          }
          .onMove { servers.move(from: $0, to: $1) }
          Button {
            adding = true
          } label: {
            Label("Server hinzufügen", systemImage: "plus")
          }
        } header: {
          Text("Server")
        } footer: {
          Text("Komga, Calibre-Web und andere OPDS-Kataloge. Nach links wischen zum Entfernen.")
        }

        Section {
          HStack {
            Text("Geladene Bücher")
            Spacer()
            Text(usage.map { Formatting.bytes($0.downloads) } ?? "…").foregroundColor(.secondary)
          }
          HStack {
            Text("Zwischenspeicher")
            Spacer()
            Text(usage.map { Formatting.bytes($0.cache) } ?? "…").foregroundColor(.secondary)
          }
          Button("Zwischenspeicher leeren") {
            downloads.clearCache()
            Task { usage = await downloads.storageUsage() }
          }
          Button("Alle lokalen Dateien löschen", role: .destructive) {
            confirmDeleteAll = true
          }
        } header: {
          Text("Speicher")
        } footer: {
          Text("Bücher werden beim Öffnen geladen und zwischengespeichert. Geladene Bücher bleiben auch ohne Verbindung lesbar. Lesefortschritt und Bibliothek bleiben beim Löschen erhalten.")
        }

        Section {
          HStack {
            Text("Version")
            Spacer()
            Text(Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "")
              .foregroundColor(.secondary)
          }
          Text("EPUB, MOBI, AZW3, PDF, CBZ und TXT; CBR und CB7 über Komga. Lesen mit Readium, MOBI-Umwandlung mit libmobi.")
            .font(.footnote)
            .foregroundColor(.secondary)
        } header: {
          Text("Über")
        }
      }
      .listStyle(.insetGrouped)
      .navigationTitle("Einstellungen")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .confirmationAction) {
          Button("Fertig") { dismiss() }
        }
      }
      .task { usage = await downloads.storageUsage() }
      .sheet(item: $editing) { server in
        ServerEditView(existing: server).environmentObject(servers)
      }
      .sheet(isPresented: $adding) {
        ServerEditView(existing: nil).environmentObject(servers)
      }
      .confirmationDialog(
        "Alle lokalen Dateien löschen?",
        isPresented: $confirmDeleteAll,
        titleVisibility: .visible
      ) {
        Button("Alles löschen", role: .destructive) {
          downloads.deleteAll()
          Task { usage = await downloads.storageUsage() }
        }
      } message: {
        Text("Alle geladenen Bücher, umgewandelten Dateien und Cover werden von diesem Gerät gelöscht. Auf den Servern bleibt alles erhalten.")
      }
      .confirmationDialog(
        "Server entfernen?",
        isPresented: Binding(get: { confirmRemove != nil }, set: { if !$0 { confirmRemove = nil } }),
        titleVisibility: .visible,
        presenting: confirmRemove
      ) { server in
        Button("\(server.displayName) entfernen", role: .destructive) {
          servers.remove(server)
          Task { usage = await downloads.storageUsage() }
        }
      } message: { _ in
        Text("Geladene Bücher und der Lesefortschritt dieses Servers werden vom Gerät gelöscht.")
      }
    }
    .navigationViewStyle(.stack)
  }
}

struct ServerEditView: View {
  let existing: ServerConfig?
  @EnvironmentObject private var servers: ServerStore
  @Environment(\.dismiss) private var dismiss

  @State private var kind: ServerKind = .komga
  @State private var name = ""
  @State private var url = ""
  @State private var username = ""
  @State private var secret = ""
  @State private var usesAPIKey = false
  @State private var kosyncEnabled = false
  @State private var kosyncURL = ""
  @State private var kosyncUser = ""
  @State private var kosyncSecret = ""
  @State private var saving = false
  @State private var error: String?

  var body: some View {
    NavigationView {
      Form {
        Section {
          Picker("Art", selection: $kind) {
            ForEach(ServerKind.allCases) { Text($0.title).tag($0) }
          }
          .pickerStyle(.segmented)
          .disabled(existing != nil)
        } footer: {
          Text(kindHint)
        }

        Section("Verbindung") {
          TextField("Name (optional)", text: $name)
          TextField(kind.urlPlaceholder, text: $url)
            .keyboardType(.URL)
            .textContentType(.URL)
            .autocapitalization(.none)
            .disableAutocorrection(true)
        }

        Section("Anmeldung") {
          if kind == .komga {
            Toggle("API-Schlüssel verwenden", isOn: $usesAPIKey)
          }
          if !(kind == .komga && usesAPIKey) {
            TextField("Benutzername", text: $username)
              .textContentType(.username)
              .autocapitalization(.none)
              .disableAutocorrection(true)
          }
          SecureField(kind == .komga && usesAPIKey ? "API-Schlüssel" : "Passwort", text: $secret)
            .textContentType(.password)
        }

        if kind != .komga {
          Section {
            Toggle("KOReader-Sync", isOn: $kosyncEnabled.animation())
            if kosyncEnabled {
              TextField("https://server/kosync", text: $kosyncURL)
                .keyboardType(.URL)
                .autocapitalization(.none)
                .disableAutocorrection(true)
              TextField("Benutzername", text: $kosyncUser)
                .autocapitalization(.none)
                .disableAutocorrection(true)
              SecureField("Passwort", text: $kosyncSecret)
            }
          } header: {
            Text("Lesefortschritt")
          } footer: {
            Text(kind == .calibreWeb
              ? "Calibre-Web speichert nur „Gelesen“. Für den genauen Fortschritt kannst du einen KOReader-Sync-Server angeben, etwa den von Calibre-Web-Automated."
              : "Optional: ein KOReader-Sync-Server für den Lesefortschritt.")
          }
        }

        if let error {
          Section {
            Label(error, systemImage: "exclamationmark.triangle").foregroundColor(.red)
          }
        }
      }
      .navigationTitle(existing == nil ? "Server hinzufügen" : "Server bearbeiten")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button("Abbrechen") { dismiss() }
        }
        ToolbarItem(placement: .confirmationAction) {
          if saving {
            ProgressView()
          } else {
            Button("Sichern") { Task { await save() } }
              .disabled(url.nilIfEmpty == nil)
          }
        }
      }
      .onAppear(perform: fill)
      .interactiveDismissDisabled(saving)
    }
    .navigationViewStyle(.stack)
  }

  private var kindHint: String {
    switch kind {
    case .komga: return String(localized: "Adresse von Komga, z. B. https://komga.example.com. Fortschritt und „Gelesen“ werden synchronisiert.")
    case .calibreWeb: return String(localized: "Adresse von Calibre-Web (ohne /opds). Bücher kommen über OPDS, „Gelesen“ wird synchronisiert.")
    case .opds: return String(localized: "Vollständige Adresse des OPDS-Katalogs.")
    }
  }

  private func fill() {
    guard let existing else { return }
    kind = existing.kind
    name = existing.name
    url = existing.baseURL.absoluteString
    username = existing.username
    usesAPIKey = existing.usesAPIKey
    secret = servers.secret(for: existing)
    if let kosync = existing.kosyncURL {
      kosyncEnabled = true
      kosyncURL = kosync.absoluteString
      kosyncUser = existing.kosyncUser ?? ""
      kosyncSecret = servers.kosyncSecret(for: existing)
    }
  }

  private static func normalize(_ string: String) -> URL? {
    var value = string.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !value.isEmpty else { return nil }
    if !value.contains("://") { value = "https://" + value }
    while value.hasSuffix("/") { value.removeLast() }
    return URL(string: value)
  }

  private func save() async {
    guard var baseURL = Self.normalize(url) else {
      error = String(localized: "Bitte eine gültige Adresse eingeben.")
      return
    }
    if kind == .calibreWeb, baseURL.path.hasSuffix("/opds") {
      baseURL = baseURL.deletingLastPathComponent()
      if baseURL.absoluteString.hasSuffix("/") { baseURL = Self.normalize(baseURL.absoluteString) ?? baseURL }
    }
    var server = existing ?? ServerConfig(kind: kind, name: "", baseURL: baseURL, username: "")
    server.kind = kind
    server.name = name.trimmingCharacters(in: .whitespaces)
    server.baseURL = baseURL
    server.username = username.trimmingCharacters(in: .whitespaces)
    server.usesAPIKey = kind == .komga && usesAPIKey
    if kosyncEnabled, kind != .komga {
      guard let kosync = Self.normalize(kosyncURL) else {
        error = String(localized: "Bitte eine gültige Adresse für KOReader-Sync eingeben.")
        return
      }
      server.kosyncURL = kosync
      server.kosyncUser = kosyncUser.trimmingCharacters(in: .whitespaces)
    } else {
      server.kosyncURL = nil
      server.kosyncUser = nil
    }
    saving = true
    error = nil
    do {
      try await servers.save(server, secret: secret, kosyncSecret: kosyncEnabled ? kosyncSecret : "")
      dismiss()
    } catch {
      self.error = String(localized: "Verbindung fehlgeschlagen: \(error.localizedDescription)")
    }
    saving = false
  }
}
