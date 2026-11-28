package app.zerus.mobile

import kotlinx.coroutines.runBlocking
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ScheduledSettingsRouteTest {
    private val connectionId = "conn"
    private val id = "00000000-0000-4000-8000-000000000090"
    private fun computer(sessions: JSONArray) = JSONObject().put("id", "computer").put("online", true)
        .put("snapshot", JSONObject().put("sessions", sessions))
    private fun row(name: String, sessionId: String, run: String = "run", conversation: String = "conversation") = JSONObject()
        .put("name", name).put("session_id", sessionId).put("run_id", run).put("conversation_id", conversation)
        .put("archive_id", "").put("activity", "idle").put("phase", "idle")
    private fun intent(session: String, sessionId: String, run: String = "run") =
        SessionAction("original", Target("computer", session, run, "conversation", connectionId, sessionId = sessionId), "settings",
            JSONObject().put("model", "synthetic").toString(), status = "scheduled", pendingId = "pending", applyAttemptId = "child")

    @Test fun renamedRowYieldsTheLiveLabelNotTheStoredLabel() {
        val stored = intent("old-label", id)
        val computers = listOf(computer(JSONArray().put(row("renamed", id))))
        val live = ScheduledSettingsRoute.liveTarget(stored, connectionId, computers)
        assertNotNull(live)
        assertEquals("renamed", live!!.session)
        assertEquals(id, live.sessionId)
        assertEquals("run", live.run)
        assertEquals("conversation", live.conversation)
    }

    @Test fun idlessFirstAttemptKeepsExactLabelMatching() {
        val stored = intent("old-label", "")
        val same = ScheduledSettingsRoute.liveTarget(stored, connectionId, listOf(computer(JSONArray().put(row("old-label", "")))))
        assertNotNull(same)
        assertEquals("old-label", same!!.session)
        // Two empty IDs never count as equal: a different label is refused.
        val different = ScheduledSettingsRoute.liveTarget(stored, connectionId, listOf(computer(JSONArray().put(row("other-label", "")))))
        assertNull(different)
    }

    @Test fun retryKeepsTheExactRunWhileFirstApplyAdmitsANewRun() {
        val retry = intent("old-label", id).copy(applyAttemptId = "child")
        assertNotNull(ScheduledSettingsRoute.liveTarget(retry, connectionId, listOf(computer(JSONArray().put(row("renamed", id, run = "run"))))))
        assertNull(ScheduledSettingsRoute.liveTarget(retry, connectionId, listOf(computer(JSONArray().put(row("renamed", id, run = "new-run"))))))
        val first = intent("old-label", id).copy(applyAttemptId = "")
        assertNotNull(ScheduledSettingsRoute.liveTarget(first, connectionId, listOf(computer(JSONArray().put(row("renamed", id, run = "new-run"))))))
    }

    @Test fun twoEligibleLabelsForOneIdentityRefuseBothFirstApplyAndRetry() {
        val retry = intent("old-label", id)
        val rows = JSONArray().put(row("renamed", id)).put(row("another-label", id))
        val computers = listOf(computer(rows))
        assertNull(ScheduledSettingsRoute.liveTarget(retry, connectionId, computers))
        assertNull(ScheduledSettingsRoute.liveTarget(retry.copy(applyAttemptId = ""), connectionId, computers))
    }

    @Test fun firstApplyAfterResumeNeedsTheNativeInspectionId() {
        val first = intent("old-label", id).copy(applyAttemptId = "")
        val ready = row("renamed", id, run = "new-run")
        val target = requireNotNull(ScheduledSettingsRoute.liveTarget(first, connectionId, listOf(computer(JSONArray().put(ready)))))
        assertTrue(ScheduledSettingsRoute.matchesInspection(target, ready))
        val missingId = JSONObject(ready.toString()).apply { remove("session_id") }
        assertFalse(ScheduledSettingsRoute.matchesInspection(target, missingId))
        assertFalse(ScheduledSettingsRoute.matchesInspection(target,
            row("renamed", "00000000-0000-4000-8000-000000000091", run = "new-run")))
        assertFalse(ScheduledSettingsRoute.matchesInspection(target, row("renamed", id, run = "run")))

        val legacy = first.copy(target = first.target.copy(sessionId = ""))
        val legacyReady = row(legacy.target.session, "", run = "new-run").apply { remove("session_id") }
        val legacyRoute = requireNotNull(ScheduledSettingsRoute.liveTarget(legacy, connectionId,
            listOf(computer(JSONArray().put(legacyReady)))))
        assertTrue(ScheduledSettingsRoute.matchesInspection(legacyRoute, legacyReady))
        assertFalse(ScheduledSettingsRoute.matchesInspection(legacyRoute, missingId))
    }

    @Test fun relayPostsTheLiveLabelNotTheStoredLabel() = runBlocking {
        val server = MockWebServer()
        server.enqueue(MockResponse().setResponseCode(200).setBody("""{"request_id":"req-1"}"""))
        server.start()
        try {
            val connection = Connection("conn", "label", server.url("/").toString(), "token", protocolVersion = 1)
            val api = RelayApi(OkHttpClient())
            val live = Target("computer", "renamed", "run", "conversation", "conn", sessionId = id)
            api.submit(connection, live, "inspect", JSONObject(), "req-1", SendAttempt())
            val recorded = server.takeRequest()
            assertEquals("renamed", JSONObject(recorded.body.readUtf8()).getString("session"))
        } finally {
            server.shutdown()
        }
    }
}
