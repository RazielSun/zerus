package app.zerus.mobile

import org.junit.Assert.*
import org.junit.Test
import org.json.JSONObject
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking

/**
 * Contract for the live parent Terminal's two recovery actions (zerus-4ayxb):
 * Check delivery reuses [ZerusViewModel.checkOutgoing]; Dismiss reuses
 * [ZerusViewModel.dismissOutgoing] through [MessageChanges.dismissOutgoing].
 * Both entries share [TerminalBlocker.allowed] as their first gate. Neither action
 * may send, replay, press Enter, clear native input or change the native composer,
 * and a stale Terminal callback (navigation, round-trip or replaced blocker) is a no-op.
 */
class TerminalDeliveryReviewTest {
    private val target = Target("computer", "session", "run", "conversation", "workspace")
    private val request = "11111111-1111-4111-8111-111111111111"
    private val file = Attachment("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa", "fixture.txt", "text/plain", 7, "a".repeat(64))
    private val original = OutgoingMessage(request, target, "Original saved message", listOf(file), 100.0,
        status = "uncertain", error = "Delivery is unconfirmed.")
    private val editor = Draft(target, "Next distinct composition")

    private fun vectors() = JSONObject(java.io.File("../../../services/mobile/vectors/send_outcome/outcomes.json").readText())
        .getJSONArray("vectors").objects()

    @Test fun dismissOnlyUnblocksTheWarningAndNeverSendsOrTouchesTheEditor() {
        val buffer = TerminalBuffer(target, "binding", "buffered input")
        val state = MessageState(drafts = listOf(editor), outgoing = listOf(original), terminalBuffers = listOf(buffer))
        val dismissed = MessageChanges.dismissOutgoing(state, original)
        val kept = dismissed.outgoing.single()
        // no new request, no status change, payload and identity stay frozen
        assertEquals(1, dismissed.outgoing.size)
        assertEquals("uncertain", kept.status)
        assertEquals(original.text, kept.text)
        assertEquals(original.attachments, kept.attachments)
        assertEquals(original.requestId, kept.requestId)
        assertEquals(original.target, kept.target)
        assertEquals(original.createdAt, kept.createdAt, 0.0)
        assertTrue(kept.deliveryDismissed)
        assertFalse(kept.blocksSending)
        // the editor and the native terminal buffer are untouched
        assertEquals(listOf(editor), dismissed.drafts)
        assertEquals(listOf(buffer), dismissed.terminalBuffers)
    }

    @Test fun staleOrSettledSelectionIsANoOpForDismiss() {
        val state = MessageState(drafts = listOf(editor), outgoing = listOf(original))
        val stale = listOf(
            original.copy(text = "changed payload"),
            original.copy(attachments = emptyList()),
            original.copy(target = target.copy(run = "other-run")),
            original.copy(target = target.copy(conversation = "other-conversation")),
            original.copy(requestId = "22222222-2222-4222-8222-222222222222"),
            original.copy(status = "submitted"),
            original.copy(status = "recorded"),
            original.copy(status = "sending"),
            original.copy(deliveryDismissed = true))
        stale.forEach { assertSame(state, MessageChanges.dismissOutgoing(state, it)) }
    }

    @Test fun terminalGenerationRejectsAStaleCallbackAcrossANavigationRoundTrip() {
        val targetA = target
        val targetB = target.copy(session = "session-b", run = "run-b", conversation = "conversation-b")
        // The buttons render on A at generation 0; A -> B -> A advances it twice.
        val captured = 0L
        val afterRoundTrip = 2L
        // Regression 1: the stale callback captured before the round trip is a no-op.
        assertFalse(TerminalBlocker.allowed(original, captured, afterRoundTrip, targetA, terminalVisible = true, outgoing = listOf(original)))
        // Regression 2: a fresh callback rendered on A after returning still works.
        assertTrue(TerminalBlocker.allowed(original, afterRoundTrip, afterRoundTrip, targetA, terminalVisible = true, outgoing = listOf(original)))
        // Regression 3: a blocker replaced on A is a no-op even at the current generation.
        val next = original.copy(requestId = "22222222-2222-4222-8222-222222222222")
        assertFalse(TerminalBlocker.allowed(original, afterRoundTrip, afterRoundTrip, targetA, terminalVisible = true, outgoing = listOf(next)))
        // Same request id but a changed row (status/error/content) is also a no-op — full row identity.
        val changedRow = original.copy(error = "New receipt error")
        assertFalse(TerminalBlocker.allowed(original, afterRoundTrip, afterRoundTrip, targetA, terminalVisible = true, outgoing = listOf(changedRow)))
        assertFalse(TerminalBlocker.allowed(original, afterRoundTrip, afterRoundTrip, targetA, terminalVisible = true, outgoing = listOf(original.copy(status = "submitted"))))
        // Navigation to B and a closed Terminal both reject, independent of generation.
        assertFalse(TerminalBlocker.allowed(original, captured, captured, targetB, terminalVisible = true, outgoing = listOf(original)))
        assertFalse(TerminalBlocker.allowed(original, captured, captured, targetA, terminalVisible = false, outgoing = listOf(original)))
        // A changed connection/machine/session/run/conversation never matches.
        val moved = original.copy(target = target.copy(computerId = "other-computer"))
        assertFalse(TerminalBlocker.allowed(moved, captured, captured, targetA, terminalVisible = true, outgoing = listOf(moved)))
    }

    @Test fun terminalReviewEntryRejectsStaleAndChangedBlockersAndRunsFreshEffects() = runBlocking {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val buffer = TerminalBuffer(target, "binding", "buffered input")
            val state = MessageState(drafts = listOf(editor), outgoing = listOf(original), terminalBuffers = listOf(buffer))
            val actor = OrderedStatePersistence(state, scope, { }, Dispatchers.Unconfined)

            var reads = 0
            var writes = 0
            var currentGen = 0L
            var selectedTarget: Target? = target
            var terminalVisible = true
            var outgoing: List<OutgoingMessage> = listOf(original)

            val review = TerminalDeliveryReview(
                currentGeneration = { currentGen },
                selectedTarget = { selectedTarget },
                terminalVisible = { terminalVisible },
                outgoing = { outgoing },
                checkDelivery = { reads++ },
                persist = { reduce -> writes++; actor.durable(reduce) })

            // Stale A -> B -> A callback: captured generation 0, current 2 — zero reads, zero writes.
            currentGen = 2L
            review.check(original, capturedGeneration = 0L)
            review.dismiss(original, capturedGeneration = 0L)
            assertEquals(0, reads); assertEquals(0, writes)
            assertFalse(actor.durableState.outgoing.single().deliveryDismissed)

            // Changed blocker under the same UUID: a different row is now the blocker — zero effects.
            outgoing = listOf(original.copy(error = "New receipt error"))
            review.check(original, capturedGeneration = 2L)
            review.dismiss(original, capturedGeneration = 2L)
            assertEquals(0, reads); assertEquals(0, writes)

            // Fresh render: the current blocker matches — Check reads once, Dismiss writes once.
            outgoing = listOf(original)
            review.check(original, capturedGeneration = 2L)
            assertEquals(1, reads)
            review.dismiss(original, capturedGeneration = 2L)
            assertEquals(1, writes)
            assertTrue(actor.durableState.outgoing.single().deliveryDismissed)
            assertFalse(actor.durableState.outgoing.single().blocksSending)
            assertEquals(listOf(editor), actor.durableState.drafts)
            assertEquals(listOf(buffer), actor.durableState.terminalBuffers)
        } finally { scope.cancel() }
    }

    @Test fun dismissReducerOnlyDismissesTheExactCurrentBlocker() {
        val targetA = target
        // A is the captured blocker; B is committed as the newer blocker (different request id).
        val b = original.copy(requestId = "22222222-2222-4222-8222-222222222222")
        val ab = MessageState(outgoing = listOf(original, b))
        assertEquals(ab, MessageChanges.dismissTerminalBlocker(ab, original))
        assertFalse(ab.outgoing.first().deliveryDismissed)
        assertFalse(ab.outgoing.last().deliveryDismissed)
        // The same request id but a changed row (content differs) is also not the blocker anymore.
        val changed = original.copy(error = "New receipt error")
        assertEquals(MessageState(outgoing = listOf(changed)),
            MessageChanges.dismissTerminalBlocker(MessageState(outgoing = listOf(changed)), original))
        // Only when the captured row is still the exact current blocker is it dismissed.
        val dismissed = MessageChanges.dismissTerminalBlocker(MessageState(outgoing = listOf(original)), original)
        assertTrue(dismissed.outgoing.single().deliveryDismissed)
        // A different frozen target never matches.
        val moved = original.copy(target = target.copy(session = "other"))
        assertEquals(MessageState(outgoing = listOf(original)),
            MessageChanges.dismissTerminalBlocker(MessageState(outgoing = listOf(original)), moved))
    }

    @Test fun checkDeliverySettlesTheExactOriginalAndNeverEnqueuesANewSend() {
        for (v in vectors()) {
            val w = v.getJSONObject("send").getJSONObject("payload")
            val b = w.getJSONObject("binding"); val p = w.getJSONObject("payload")
            val t = Target(b.string("computer_id"), b.string("session"), b.string("run_id"), b.string("conversation_id"), "gateway")
            val files = if (p.getJSONArray("attachments").length() == 0) emptyList()
                else listOf(Attachment("55555555-5555-4555-8555-555555555555", "note.txt", "text/plain", 5, SendReceiptRecovery.hash("hello")))
            val row = OutgoingMessage(b.string("message_request_id"), t, p.string("text"), files, 1.0, "uncertain")
            val intent = NativeSendOutcome.freeze(row, p, b.string("provider"), b.string("machine_id"), b.string("session_id"), b.string("native_encoding"))!!
            val captured = row.copy(nativeSendIntent = intent)
            val state = MessageState(outgoing = listOf(captured))
            val receipt = JSONObject().put("request_id", captured.requestId).put("state", "failed").put("result", v.getJSONObject("not_sent"))
            val settled = NativeSendOutcome.settleReceipt(state, captured, receipt, 100, 99)
            // The check path only transitions the saved original; it never mints a new send row.
            assertEquals(1, settled.outgoing.size)
            assertEquals(setOf(captured.requestId), settled.outgoing.map { it.requestId }.toSet())
            assertTrue(settled.outgoing.none { it.status == "sending" })
            assertEquals("failed", settled.outgoing.single().status)
            assertEquals(captured.text, settled.outgoing.single().text)
            assertEquals(captured.attachments, settled.outgoing.single().attachments)
        }
    }
}
