// Run with Node after npm ci in client/. Local fixtures only, using two real
// Codex clients on a private socket. Never attach to a user's tmux or Codex.
import assert from "node:assert/strict";
import { once } from "node:events";
import { execFileSync, spawn } from "node:child_process";
import {
  readFileSync,
  existsSync,
  mkdtempSync,
  writeFileSync,
  mkdirSync,
  rmSync,
  realpathSync,
} from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { randomUUID, createHash } from "node:crypto";
import { setTimeout as sleep } from "node:timers/promises";
import { zstdDecompressSync } from "node:zlib";

const WebSocket = createRequire(
  new URL("../../client/package.json", import.meta.url),
)("ws");
const args = process.argv.slice(2);
if (args.length && (args.length !== 2 || args[0] !== "--report"))
  throw Error("Usage: node terminal-demo.mjs [--report NEW_FILE.html]");
const root = realpathSync(mkdtempSync("/tmp/zvoice-"));
const cwd = join(root, "project");
const socket = join(root, "agent.sock");
const term = join(root, "term.sock");
const model = "gpt-6.3-astra";
const label = "[Voice message]";
const env = {
  HOME: root,
  CODEX_HOME: root,
  PATH: process.env.PATH,
  LANG: "C.UTF-8",
  TERM: "xterm-256color",
  XDG_CONFIG_HOME: root,
  XDG_STATE_HOME: root,
  XDG_CACHE_HOME: root,
};
const run = (bin, ...args) =>
  execFileSync(bin, args, {
    cwd,
    env,
    timeout: 8_000,
    stdio: ["ignore", "pipe", "pipe"],
  });
const tmux = (...args) =>
  run("tmux", "-S", term, "-f", "/dev/null", ...args).toString();
const screen = () =>
  tmux("capture-pane", "-p", "-S", "-80", "-t", "demo").trim();
const requests = [];
let server,
  ws,
  agent,
  log = "",
  seq = 0;
const pending = new Map();
const rpc = (method, params) =>
  new Promise((resolve, reject) => {
    const id = ++seq;
    const timer = setTimeout(() => {
      pending.delete(id);
      reject(new Error("Timed out: " + method));
    }, 8000);
    pending.set(id, (msg) => {
      clearTimeout(timer);
      if (msg.error) reject(new Error(method + ": " + msg.error.message));
      else resolve(msg.result);
    });
    ws.send(JSON.stringify({ jsonrpc: "2.0", id, method, params }));
  });
async function waitFor(name, probe, ms = 10000) {
  const until = Date.now() + ms;
  while (Date.now() < until) {
    const value = await probe();
    if (value) return value;
    await sleep(100);
  }
  throw Error("Timed out: " + name);
}
function mock(req, res) {
  if (req.method !== "POST" || !req.url.startsWith("/v1/responses")) {
    res.writeHead(404).end();
    return;
  }
  const chunks = [];
  req.on("data", (b) => chunks.push(b));
  req.on("end", () => {
    let bytes = Buffer.concat(chunks);
    if (req.headers["content-encoding"] === "zstd")
      bytes = zstdDecompressSync(bytes);
    const input = JSON.parse(bytes.toString());
    const last = input.input.filter((i) => i.role === "user").at(-1);
    const userTurn = last?.content?.some(
      (c) =>
        c.type === "input_audio" ||
        c.text === "DEMO_BEFORE" ||
        c.text === "DEMO_AFTER",
    );
    // Codex can make an independent title-generation request.
    const n = userTurn
      ? requests.push({ last, model: input.model, history: input.input })
      : 0;
    const text = n ? "DEMO_REPLY_" + n : "Voice demo";
    const message = {
      type: "message",
      id: "msg_" + n,
      role: "assistant",
      status: "completed",
      content: [{ type: "output_text", text, annotations: [] }],
    };
    const response = {
      id: "resp_" + n,
      status: "completed",
      output: [message],
      model,
    };
    res.writeHead(200, { "content-type": "text/event-stream" });
    const emit = (type, body) =>
      res.write("data: " + JSON.stringify({ type, ...body }) + "\n\n");
    emit("response.created", {
      response: { id: response.id, status: "in_progress" },
    });
    emit("response.output_item.added", {
      item: { ...message, status: "in_progress", content: [] },
      output_index: 0,
    });
    emit("response.output_text.delta", {
      item_id: message.id,
      output_index: 0,
      content_index: 0,
      delta: text,
    });
    emit("response.output_item.done", { item: message, output_index: 0 });
    emit("response.completed", { response });
    res.end();
  });
}

try {
  mkdirSync(cwd);
  const resolver = join(root, "resolver");
  execFileSync(
    "rustc",
    [
      "--edition",
      "2024",
      "-D",
      "warnings",
      fileURLToPath(new URL("./contract.rs", import.meta.url)),
      "-o",
      resolver,
    ],
    { timeout: 30000 },
  );
  const route = (provider, inputs) =>
    run(resolver, model, provider, ...inputs)
      .toString()
      .trim();
  const voice = join(root, "fixture.wav"),
    sample = join(root, "sample.wav");
  run(
    "espeak-ng",
    "-v",
    "ru",
    "-s",
    "138",
    "-w",
    voice,
    "Ответь одним словом и четырьмя цифрами. Слово — лимон. Код: четыре, семь, два, восемь. Повторяю. лимон. четыре, семь, два, восемь.",
  );
  run(
    "ffmpeg",
    "-v",
    "error",
    "-i",
    voice,
    "-ar",
    "16000",
    "-ac",
    "1",
    "-c:a",
    "pcm_s16le",
    sample,
  );
  const audio = readFileSync(sample);
  const fingerprint = createHash("sha256")
    .update(audio)
    .digest("hex")
    .slice(0, 16);
  const url = "data:audio/wav;base64," + audio.toString("base64");
  server = createServer(mock).listen(0, "127.0.0.1");
  await once(server, "listening");
  writeFileSync(
    join(root, "config.toml"),
    `model = "${model}"
model_provider = "fixture"
approval_policy = "never"
sandbox_mode = "read-only"
check_for_update_on_startup = false
[analytics]
enabled = false
[projects."${cwd}"]
trust_level = "trusted"
[model_providers.fixture]
name = "Fixture"
wire_api = "responses"
base_url = "http://127.0.0.1:${server.address().port}/v1"
request_max_retries = 0
stream_max_retries = 0
supports_websockets = false
`,
  );
  const version = run("codex", "--version").toString().trim();
  console.log(version, "/ synthetic WAV", fingerprint);
  agent = spawn("codex", ["app-server", "--listen", "unix://" + socket], {
    cwd,
    env,
    stdio: ["ignore", "ignore", "pipe"],
  });
  agent.stderr.on("data", (b) => (log = (log + b).slice(-2000)));
  await waitFor("private socket", () => existsSync(socket));
  ws = new WebSocket("ws+unix://" + socket + ":/", {
    handshakeTimeout: 5000,
    perMessageDeflate: false,
  });
  await once(ws, "open");
  ws.on("message", (raw) => {
    const msg = JSON.parse(raw.toString());
    if (pending.has(msg.id)) {
      pending.get(msg.id)(msg);
      pending.delete(msg.id);
    }
  });
  await rpc("initialize", {
    clientInfo: {
      name: "zerus_voice_demo",
      title: "Voice demo",
      version: "0.1.0",
    },
  });
  ws.send(
    JSON.stringify({ jsonrpc: "2.0", method: "initialized", params: {} }),
  );
  const modalities = async () =>
    (
      await rpc("model/list", { includeHidden: true, modelProvider: "fixture" })
    ).data.find((m) => m.id === model)?.inputModalities ?? [];
  const inputs = await modalities();
  assert.equal(route("unqualified", inputs), "transcribe");
  assert.equal(route("fixture", ["text", "image"]), "transcribe");
  assert.equal(route("fixture", inputs), "direct");
  tmux(
    "new-session",
    "-d",
    "-x",
    "112",
    "-y",
    "34",
    "-s",
    "demo",
    "-c",
    cwd,
    "codex",
    "--remote",
    "unix://" + socket,
    "--model",
    model,
    "--no-alt-screen",
  );
  const threadId = await waitFor("TUI thread", async () => {
    const result = await rpc("thread/loaded/list", {});
    return result.data.length === 1 && result.data[0];
  });
  console.log("The TUI opened one thread on the private server.");
  const read = async () =>
    (await rpc("thread/read", { threadId, includeTurns: true })).thread;
  const type = async (text) => {
    tmux("send-keys", "-t", "demo", "-l", text);
    await sleep(280);
    tmux("send-keys", "-t", "demo", "Enter");
  };
  await waitFor("TUI ready", () => screen().includes("›"));
  await type("DEMO_BEFORE");
  await waitFor("first text reply", () => screen().includes("DEMO_REPLY_1"));
  const before = await waitFor("idle boundary", async () => {
    const thread = await read();
    return (
      thread.status.type === "idle" &&
      thread.turns.length === 1 &&
      thread.turns[0].status === "completed" &&
      thread
    );
  });
  assert.equal(before.id, threadId);
  assert.equal(requests[0].last.content.at(-1).text, "DEMO_BEFORE");
  assert.equal(requests[0].model, model);
  assert.equal(route(before.modelProvider, await modalities()), "direct");
  console.log(
    "First typed turn reached the fixture and the TUI received its reply.",
  );
  const clientUserMessageId = randomUUID();
  const turn = await rpc("turn/start", {
    threadId,
    clientUserMessageId,
    model,
    input: [
      { type: "text", text: label },
      { type: "audio", url },
    ],
  });
  await waitFor("voice at fixture", () => requests.length >= 2);
  assert.equal(requests[1].model, model);
  const content = requests[1].last.content;
  assert.deepEqual(
    content.map((c) => c.type),
    ["input_text", "input_audio"],
  );
  assert.equal(content[0].text, label);
  assert.ok(content[1].audio_url === url);
  console.log("Second client delivered the exact WAV as audio.");
  await waitFor("audio turn in TUI", () => {
    const ui = screen();
    return ui.includes(label) && ui.includes("DEMO_REPLY_2");
  });
  await waitFor(
    "completed audio",
    async () => (await read()).turns[1]?.status === "completed",
  );
  console.log("The existing TUI showed the label and reply to audio.");
  await type("DEMO_AFTER");
  await waitFor("follow-up text reply", () =>
    screen().includes("DEMO_REPLY_3"),
  );
  const result = await waitFor("complete thread", async () => {
    const thread = await read();
    return thread.turns[2]?.status === "completed" && thread;
  });
  assert.equal(result.id, threadId);
  assert.equal(result.turns.length, 3);
  assert.equal(result.turns[1].id, turn.turn.id);
  const messages = result.turns.flatMap((t) =>
    t.items.filter((i) => i.type === "userMessage"),
  );
  assert.equal(messages.length, 3);
  assert.equal(messages[1].clientId, clientUserMessageId);
  assert.deepEqual(
    messages[1].content.map((c) => c.type),
    ["text", "audio"],
  );
  assert.ok(messages[1].content[1].url === url);
  assert.equal(messages[2].content.at(-1).text, "DEMO_AFTER");
  assert.equal(requests.length, 3);
  const retained = requests[2].history.some(
    (i) =>
      i.role === "user" &&
      i.content.some((c) => c.type === "input_audio" && c.audio_url === url),
  );
  console.log(
    "One thread, three completed turns, matching audio and client ID. Prior WAV in next model request:",
    retained,
  );
  const display = screen();
  const excerpt = display.slice(
    display.indexOf("› DEMO_BEFORE"),
    display.lastIndexOf("DEMO_REPLY_3") + "DEMO_REPLY_3".length,
  );
  assert.ok(
    excerpt.includes("› DEMO_BEFORE") &&
      excerpt.includes("› " + label) &&
      excerpt.includes("› DEMO_AFTER"),
  );
  console.log(excerpt);
  if (args.length) {
    const { report } = await import("./report.mjs");
    writeFileSync(
      args[1],
      report({ version, model, url, fingerprint, excerpt, retained }),
      { flag: "wx", mode: 0o600 },
    );
  }
} catch (error) {
  console.error(error.message.slice(0, 250));
  try {
    console.error(screen().slice(-1100));
  } catch {}
  console.error("Fixture requests", requests.length);
  console.error(log.slice(-600));
  process.exitCode = 1;
} finally {
  ws?.terminate();
  try {
    tmux("kill-session", "-t", "demo");
  } catch {}
  if (agent && agent.exitCode === null) {
    agent.kill("SIGTERM");
    await Promise.race([once(agent, "exit"), sleep(1500)]);
  }
  server?.closeAllConnections();
  server?.close();
  rmSync(root, { recursive: true, force: true });
}
