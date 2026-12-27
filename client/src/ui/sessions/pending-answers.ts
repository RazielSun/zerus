import type { Session } from "./types";
import { CODEX_QUEUE_RECEIPT, mergeCodexQueueReceipts, type QueueReceiptEvent } from "./codex-queue-receipts";
import { receiptFiles } from "./transcript";

type State = Record<string, unknown>;
const object = (v: unknown): v is State => !!v && typeof v === "object" && !Array.isArray(v);
export const receiptUuid = (id: unknown): id is string => typeof id === "string" && /[1-9a-f]/.test(id)
  && /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/.test(id);

interface Answer {
  request: string;
  at: number;
  question: string;
  answer: string;
}

/** Only the host's exact submission counts. A locked form, an accepted tool
 * call or a question closed by a new turn says nothing about delivery. */
function submitted(card: unknown, state: State): Answer | undefined {
  if (!object(card) || card.source !== "codex_async" || card.optional !== true
    || card.run_id !== state.run_id || card.conversation_id !== state.conversation_id
    || typeof card.question_id !== "string" || !card.question_id || typeof card.question_hash !== "string" || !card.question_hash
    || !Array.isArray(card.questions) || card.questions.length !== 1) return;
  const receipt = card.answer_delivery;
  if (!object(receipt) || receipt.status !== "submitted" || !receiptUuid(receipt.request_id)
    || receipt.run_id !== card.run_id || receipt.conversation_id !== card.conversation_id
    || receipt.question_id !== card.question_id || receipt.question_hash !== card.question_hash
    || typeof receipt.submitted_at !== "number" || !(receipt.submitted_at > 0 && receipt.submitted_at <= 8.64e12)
    || !Array.isArray(receipt.answers) || receipt.answers.length !== 1) return;
  const item = card.questions[0], reply = receipt.answers[0];
  if (!object(item) || !object(reply) || reply.skip || typeof item.id !== "string" || !item.id || reply.question_id !== item.id
    || typeof item.question !== "string" || !item.question || item.question.length > 8192
    || !Array.isArray(reply.selected_option_ids) || reply.selected_option_ids.length > 1) return;
  let answer = reply.text;
  if (reply.selected_option_ids.length) {
    const choice = reply.selected_option_ids[0];
    if (typeof choice !== "string" || !choice || answer || !Array.isArray(item.options) || item.options.length > 20) return;
    const matches = item.options.filter(option => object(option) && option.id === choice);
    if (matches.length !== 1) return;
    answer = matches[0].label;
  }
  if (typeof answer !== "string" || answer.length > 4096 || !answer.trim()) return;
  return { request: receipt.request_id, at: receipt.submitted_at, question: item.question, answer };
}

export interface AnswerSnapshot {
  session: string;
  run: string;
  conversation: string;
  answers: Answer[];
}

/** A partial question index can temporarily omit every Codex card. Retain
 * only this follow's last receipts until the next complete inspection. */
export function pendingAnswers(session: Session | undefined, state: State | undefined, previous?: AnswerSnapshot): AnswerSnapshot | undefined {
  if (session?.cmd !== "codex" || session.archiveId || session.state === "archived"
    || !session.runId || !session.conversationId || state?.run_id !== session.runId
    || state.conversation_id !== session.conversationId) return;
  const found = new Map<string, Answer>();
  for (const card of Array.isArray(state.pending_questions) ? state.pending_questions : []) {
    const answer = submitted(card, state);
    if (answer) found.set(answer.request, answer);
  }
  if (!found.size && state.pending_questions_complete === false && previous?.session === session.key
    && previous.run === session.runId && previous.conversation === session.conversationId) return previous;
  if (!found.size) return;
  // Shared terminals already have a receipt in the timeline. Let the same
  // projection validate its scope, identities and attachments before hiding ours.
  if (Array.isArray(state.codex_queued_messages) && state.codex_queued_messages.length) {
    for (const row of mergeCodexQueueReceipts([], state, [], receiptFiles) as readonly QueueReceiptEvent[]) {
      if (row[CODEX_QUEUE_RECEIPT] && receiptUuid(row.request_id) && row.question_replies?.length === 1) found.delete(row.request_id);
    }
  }
  if (!found.size) return;
  const answers = [...found.values()].sort((a, b) => b.at - a.at);
  return { session: session.key, run: session.runId, conversation: session.conversationId, answers };
}
