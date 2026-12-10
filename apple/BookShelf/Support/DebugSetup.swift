#if DEBUG
  import Foundation

  /// Simulator testing: `-addServer "kind|name|url|user|secret"` (repeatable) sets up servers without typing,
  /// `-resetAll` clears everything first.
  enum DebugSetup {
    static func run() {
      let args = ProcessInfo.processInfo.arguments
      if args.contains("-resetAll") {
        UserDefaults.standard.removeObject(forKey: "servers")
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        try? FileManager.default.removeItem(at: support.appendingPathComponent("library.json"))
        try? FileManager.default.removeItem(at: support.appendingPathComponent("Downloads"))
      }
      var servers: [ServerConfig] = []
      if let data = UserDefaults.standard.data(forKey: "servers"), let saved = try? JSONDecoder().decode([ServerConfig].self, from: data) {
        servers = saved
      }
      var index = 0
      while let i = args[index...].firstIndex(of: "-addServer"), i + 1 < args.count {
        let parts = args[i + 1].components(separatedBy: "|")
        index = i + 2
        guard parts.count >= 5, let kind = ServerKind(rawValue: parts[0]), let url = URL(string: parts[2]) else { continue }
        if servers.contains(where: { $0.baseURL == url && $0.kind == kind }) { continue }
        var server = ServerConfig(kind: kind, name: parts[1], baseURL: url, username: parts[3])
        if parts.count >= 8, let kosync = URL(string: parts[5]) {
          server.kosyncURL = kosync
          server.kosyncUser = parts[6]
          Keychain.write(parts[7], account: "kosync-\(server.id.uuidString)")
        }
        Keychain.write(parts[4], account: "secret-\(server.id.uuidString)")
        servers.append(server)
      }
      if let data = try? JSONEncoder().encode(servers) {
        UserDefaults.standard.set(data, forKey: "servers")
      }
    }
  }
#endif
