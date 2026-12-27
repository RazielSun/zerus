package app.zerus.mobile

import org.json.JSONObject

/** Reuse only encrypted bytes, and only within one verified membership.
 * Each read still checks the envelope, route, sender and expiry. */
internal class CatalogWireCache {
    data class Scope(val connection: String, val url: String, val device: String, val head: String)
    private data class Entry(val scope: Scope, val bytes: ByteArray)
    private val entries = linkedMapOf<String, Entry>()
    private var size = 0

    @Synchronized fun offer(scope: Scope): Map<String, ByteArray> =
        entries.filterValues { it.scope == scope }.mapValues { it.value.bytes }

    @Synchronized fun remember(scope: Scope, revision: String, envelope: JSONObject) {
        if (!revision.matches(Regex("[a-f0-9]{64}"))) return
        val bytes = envelope.toString().toByteArray()
        size -= entries.remove(revision)?.bytes?.size ?: 0
        size += bytes.size
        entries[revision] = Entry(scope, bytes)
        while (entries.size > 24 || size > 8 * 1024 * 1024) {
            size -= entries.remove(entries.keys.first())!!.bytes.size
        }
    }

    fun resolve(row: JSONObject, offered: Map<String, ByteArray>): JSONObject? {
        if (!row.optBoolean("unchanged")) return if (row.isNull("envelope")) null else row.getJSONObject("envelope")
        require(row.isNull("envelope"))
        return JSONObject(String(offered.getValue(row.getString("revision")), Charsets.UTF_8))
    }
}
