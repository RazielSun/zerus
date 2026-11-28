package app.zerus.mobile

import org.json.JSONObject

/** The verified live route for a scheduled-settings intent, rebuilt from the unique scoped catalog row. */
internal object ScheduledSettingsRoute {
    /**
     * Uses the current label of the unique eligible catalog row. An ID-less intent still needs
     * the exact saved label, and a retry still needs the original run.
     */
    fun liveTarget(intent: SessionAction, connectionId: String, computers: List<JSONObject>): Target? {
        val computer = computers.find { it.string("id") == intent.target.computerId && it.optBoolean("online") } ?: return null
        val firstApply = intent.applyAttemptId.isBlank()
        val row = computer.optJSONObject("snapshot")?.optJSONArray("sessions")?.objects().orEmpty().singleOrNull {
            it.string("session_id") == intent.target.sessionId &&
                (intent.target.sessionId.isNotBlank() || it.string("name") == intent.target.session) &&
                it.string("conversation_id") == intent.target.conversation && it.string("archive_id").isBlank() &&
                if (firstApply) it.string("activity") == "idle" && it.string("phase") == "idle"
                else it.string("run_id") == intent.target.run
        } ?: return null
        return Target(
            computerId = intent.target.computerId,
            session = row.string("name"),
            run = row.string("run_id"),
            conversation = row.string("conversation_id"),
            connectionId = connectionId,
            sessionId = row.string("session_id").takeIf(AttachmentPolicy::validId).orEmpty()
        )
    }

    /** A bound route needs the ID supplied by the inspection itself. */
    fun matchesInspection(target: Target, raw: JSONObject): Boolean =
        raw.string("name") == target.session && raw.string("run_id") == target.run &&
            raw.string("conversation_id") == target.conversation &&
            (target.sessionId.isBlank() || raw.opt("session_id") == target.sessionId)
}
