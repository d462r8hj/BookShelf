import Foundation
import Security

enum Keychain {
  private static let service = "de.raphaelhenkel.bookshelf"

  static func read(_ account: String) -> String? {
    let query: [String: Any] = [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: service,
      kSecAttrAccount as String: account,
      kSecReturnData as String: true,
      kSecMatchLimit as String: kSecMatchLimitOne,
    ]
    var result: AnyObject?
    guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess, let data = result as? Data else { return nil }
    return String(data: data, encoding: .utf8)
  }

  static func write(_ value: String?, account: String) {
    let base: [String: Any] = [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: service,
      kSecAttrAccount as String: account,
    ]
    SecItemDelete(base as CFDictionary)
    guard let value else { return }
    var attributes = base
    attributes[kSecValueData as String] = Data(value.utf8)
    attributes[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlock
    SecItemAdd(attributes as CFDictionary, nil)
  }
}

/// The interface every server type implements.
@MainActor
protocol LibraryClient: AnyObject {
  var server: ServerConfig { get }
  /// Headers needed for any request to this server (covers, files, pages).
  var authHeaders: [String: String] { get }
  func validate() async throws
  func homeShelves() async throws -> [Shelf]
  func catalog(_ ref: CatalogRef?) async throws -> CatalogPage
  func search(_ query: String) async throws -> [Book]
  func reload(_ book: Book) async throws -> Book
  func remoteProgress(for book: Book, localFile: URL?) async throws -> RemoteProgress?
  func pushProgress(_ position: ReadingPosition, for book: Book, localFile: URL?) async throws
  func setFinished(_ finished: Bool, for book: Book) async throws
  /// Whether the server can store a "read" flag.
  var supportsReadState: Bool { get }
  /// Page image requests for books the server streams page by page.
  func pageRequests(for book: Book) -> [URLRequest]?
}

extension LibraryClient {
  func request(_ url: URL, method: String = "GET") -> URLRequest {
    var request = URLRequest(url: url)
    request.httpMethod = method
    authHeaders.forEach { request.setValue($1, forHTTPHeaderField: $0) }
    return request
  }

  func getData(_ url: URL) async throws -> Data {
    try await HTTP.data(request(url)).0
  }

  func getJSON<T: Decodable>(_ type: T.Type, _ url: URL) async throws -> T {
    var request = request(url)
    request.setValue("application/json", forHTTPHeaderField: "Accept")
    let data = try await HTTP.data(request).0
    return try HTTP.jsonDecoder.decode(T.self, from: data)
  }
}

@MainActor
final class ServerStore: ObservableObject {
  static let shared = ServerStore()

  @Published private(set) var servers: [ServerConfig] = []
  private var clients: [UUID: LibraryClient] = [:]
  private let defaultsKey = "servers"

  private init() {
    if let data = UserDefaults.standard.data(forKey: defaultsKey),
      let saved = try? JSONDecoder().decode([ServerConfig].self, from: data)
    {
      servers = saved
    }
  }

  func secret(for server: ServerConfig) -> String { Keychain.read("secret-\(server.id.uuidString)") ?? "" }
  func kosyncSecret(for server: ServerConfig) -> String { Keychain.read("kosync-\(server.id.uuidString)") ?? "" }

  func server(_ id: UUID) -> ServerConfig? { servers.first { $0.id == id } }

  func client(for id: UUID) -> LibraryClient? {
    if let client = clients[id] { return client }
    guard let server = server(id) else { return nil }
    let client = Self.makeClient(server, secret: secret(for: server), kosyncSecret: kosyncSecret(for: server))
    clients[id] = client
    return client
  }

  static func makeClient(_ server: ServerConfig, secret: String, kosyncSecret: String) -> LibraryClient {
    let kosync = server.kosyncURL.map { KOSyncClient(baseURL: $0, user: server.kosyncUser ?? "", password: kosyncSecret) }
    switch server.kind {
    case .komga: return KomgaClient(server: server, secret: secret)
    case .calibreWeb: return CalibreWebClient(server: server, secret: secret, kosync: kosync)
    case .opds: return OPDSClient(server: server, secret: secret, kosync: kosync)
    }
  }

  /// Checks the connection and stores the server.
  func save(_ server: ServerConfig, secret: String, kosyncSecret: String) async throws {
    let client = Self.makeClient(server, secret: secret, kosyncSecret: kosyncSecret)
    try await client.validate()
    Keychain.write(secret, account: "secret-\(server.id.uuidString)")
    Keychain.write(kosyncSecret.isEmpty ? nil : kosyncSecret, account: "kosync-\(server.id.uuidString)")
    if let index = servers.firstIndex(where: { $0.id == server.id }) {
      servers[index] = server
    } else {
      servers.append(server)
    }
    clients[server.id] = client
    persist()
  }

  func remove(_ server: ServerConfig) {
    servers.removeAll { $0.id == server.id }
    clients[server.id] = nil
    Keychain.write(nil, account: "secret-\(server.id.uuidString)")
    Keychain.write(nil, account: "kosync-\(server.id.uuidString)")
    persist()
    LibraryStore.shared.removeAll(serverID: server.id)
    DownloadManager.shared.deleteAll(serverID: server.id)
  }

  func move(from source: IndexSet, to destination: Int) {
    servers.move(fromOffsets: source, toOffset: destination)
    persist()
  }

  /// Auth headers for a URL on one of the servers, used by the image loader.
  func headers(for url: URL) -> [String: String] {
    guard !url.isFileURL else { return [:] }
    for server in servers where url.host == server.baseURL.host && url.port == server.baseURL.port {
      return client(for: server.id)?.authHeaders ?? [:]
    }
    return [:]
  }

  private func persist() {
    if let data = try? JSONEncoder().encode(servers) {
      UserDefaults.standard.set(data, forKey: defaultsKey)
    }
  }
}
