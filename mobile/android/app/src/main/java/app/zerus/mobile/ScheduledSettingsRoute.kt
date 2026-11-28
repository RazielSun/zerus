package app.zerus.mobile

import org.json.JSONObject

/** The verified live route for a scheduled-settings intent, rebuilt from the unique scoped catalog row. */
internal object ScheduledSettingsRoute {
    /**
     * Returns the live [Target] for [intent] from the unique scoped catalog row, or null when no row
     * matches. The stored label is never reused: the row's current name, session ID, run and
     * conversation become the route, so the fresh inspect reaches the renamed session.
     */
    fun liveTarget(intent: SessionAction, connectionId: String, computers: List<JSONObject>): Target? {
        val computer = computers.find { it.string("id") == intent.target.computerId && it.optBoolean("online") } ?: return null
        val row = computer.optJSONObject("snapshot")?.optJSONArray("sessions")?.objects().orEmpty().find {
            it.string("session_id") == intent.target.sessionId &&
                (intent.target.sessionId.isNotBlank() || it.string("name") == intent.target.session) &&
                it.string("conversation_id") == intent.target.conversation && it.string("archive_id").isBlank()
        } ?: return null
        if (intent.applyAttemptId.isBlank() && (row.string("activity") != "idle" || row.string("phase") != "idle")) return null
        if (intent.applyAttemptId.isNotBlank() && row.string("run_id") != intent.target.run) return null
        return Target(
            computerId = intent.target.computerId,
            session = row.string("name"),
            run = row.string("run_id"),
            conversation = row.string("conversation_id"),
            connectionId = connectionId,
            sessionId = row.string("session_id").takeIf(AttachmentPolicy::validId).orEmpty()
        )
    }
}
