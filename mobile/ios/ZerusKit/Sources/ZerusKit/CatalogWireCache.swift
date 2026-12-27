import Foundation

/// Only immutable sealed bytes survive between reads. Every use still goes
/// through sender, membership, expiry, envelope and route verification.
final class CatalogWireCache: @unchecked Sendable {
    struct Scope: Equatable {
        let connection, url, device, head: String
    }
    private struct Entry {
        let scope: Scope, revision: String, data: Data
    }
    private let lock = NSLock()
    private var entries: [Entry] = []

    func offer(_ scope: Scope) -> [String: Data] {
        lock.withLock {
            Dictionary(uniqueKeysWithValues: entries.filter { $0.scope == scope }.map { ($0.revision, $0.data) })
        }
    }

    func remember(_ scope: Scope, revision: String, envelope: JSONObject) throws {
        guard revision.utf8.count == 64, revision.utf8.allSatisfy({ (48...57).contains($0) || (97...102).contains($0) }) else { return }
        let data = try JSON.object(envelope).data()
        lock.withLock {
            entries.removeAll { $0.revision == revision }
            entries.append(Entry(scope: scope, revision: revision, data: data))
            while entries.count > 24 || entries.reduce(0, { $0 + $1.data.count }) > 8 * 1024 * 1024 {
                entries.removeFirst()
            }
        }
    }

    func resolve(_ row: JSONObject, offered: [String: Data]) throws -> JSONObject? {
        if !row.bool("unchanged") {
            if row["envelope"]?.isNull == true { return nil }
            guard let envelope = row.object("envelope") else { throw ZerusError.invalid("Missing computer report.") }
            return envelope
        }
        guard row["envelope"]?.isNull == true, let bytes = offered[row.string("revision")],
              let envelope = try JSON.parse(bytes).object else { throw ZerusError.mismatch("Unknown computer report revision.") }
        return envelope
    }
}
