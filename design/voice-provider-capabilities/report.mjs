// Live results are dated observations. A local run only exercises the socket.
function escape(value) {
  return value
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;");
}

export function report({
  version,
  model,
  url,
  fingerprint,
  excerpt,
  retained,
}) {
  const match = fingerprint === "6ed96f72ebe2def1";
  return `<!doctype html>
<html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; media-src data:; style-src 'unsafe-inline'">
<title>Voice input in Codex | Zerus</title>
<style>
*{box-sizing:border-box}
:root{color-scheme:dark;--ink:#edf0f5;--muted:#a3afbf;--line:#313a45;--green:#73e0be;--gold:#ffcc90}
body{margin:0;background:#101318;color:var(--ink);font:15px/1.48 system-ui,sans-serif}
main{width:min(850px,92%);margin:clamp(20px,5vh,58px) auto}
header,section,.player,summary{display:flex;align-items:center;gap:14px}
header{justify-content:space-between;flex-wrap:wrap;color:var(--muted);font-size:13px}
b{color:var(--ink)}
.brand{display:flex;align-items:center;font-size:16px;gap:9px}
svg{color:var(--green)}
h1{font-size:clamp(26px,4.7vw,42px);letter-spacing:-.04em;margin:28px 0 6px;line-height:1.13}
h2{font-size:18px;letter-spacing:-.015em;margin:0}
p{margin:4px 0 14px;color:var(--muted);max-width:76ch}
.player{background:#1b2428;padding:18px 22px;border-radius:16px;justify-content:space-between;margin:23px 0 26px}
small{display:block;color:var(--muted);font-size:13px}
audio{max-width:100%;width:380px;min-width:0;height:44px}
section{justify-content:space-between;flex-wrap:wrap}
table{width:100%;margin:10px 0 14px;border-collapse:collapse;text-align:left}
td,th{border-bottom:1px solid var(--line);padding:14px 0}
th{color:var(--muted);font-size:13px;font-weight:400;padding:8px 0}
.ok{color:var(--green)}
.warn{color:var(--gold)}
.note{font-size:14px}
details{border-top:1px solid var(--line);margin-top:24px;padding-top:12px}
summary{cursor:pointer;justify-content:space-between;padding:8px 0;list-style:none;font-weight:600}
summary::-webkit-details-marker{display:none}
summary::after{content:"＋";color:var(--green)}
details[open] summary::after{content:"−"}
pre{border-radius:12px;background:#080b0f;padding:16px;white-space:pre-wrap;overflow-wrap:anywhere;line-height:1.2;color:#c7e9d8}
code{font-size:.92em;overflow-wrap:anywhere}
@media(max-width:640px){
 .player{flex-direction:column;align-items:stretch;padding:16px;gap:8px}audio{width:100%}
 table,tbody{display:block} thead{display:none}
 tr{display:grid;grid-template-columns:1fr 1fr;gap:5px 12px;border-bottom:1px solid var(--line);padding:12px 0}
 td{padding:0;border:none}
 td:nth-child(2n){text-align:right}
 td:nth-child(3){font-size:13px;color:var(--muted)}
 td:nth-child(3)::before{content:"Text control "}
 td:nth-child(4){font-size:13px}
 section{gap:4px}
}
</style>
<main>
<header><b class="brand"><svg aria-hidden="true" width="26" height="24" viewBox="0 0 26 24" fill="none" stroke="currentColor" stroke-width="2.8" stroke-linecap="round"><path d="M2 10v4m5-9v14m6-17v20m6-16v12m5-9v6"/></svg>Zerus</b> Voice input study / 27 December 2026</header>
<h1>Can Codex hear the recording?</h1>
<p>Three connections advertised audio for the same model. Only native Codex returned the word and four digits spoken in this test.</p>
<div class="player">
<div><b>Russian voice challenge</b>
<small>${match ? "Same WAV used on all three connections" : "Regenerated sample with the same phrase"}</small>
<small>16 kHz mono / synthetic speech</small></div>
<audio aria-label="Russian voice challenge" controls preload="metadata" src="${url}"></audio>
</div>
<section><h2>Live model results</h2><small>Codex 0.179.0 / gpt-6.3-astra</small></section>
<table aria-label="Results for one shared recording and a separate typed instruction">
<thead><tr><th>Connection</th><th>Audio answer</th><th>Text control</th><th>Proposed route</th></tr></thead>
<tbody><tr><td><b>Native Codex</b></td><td class="ok" lang="ru">лимон 4728</td><td class="ok">Passed</td><td>Direct audio</td></tr>
${["A", "B"].map((name) => `<tr><td><b>Routim ${name}</b></td><td class="warn" lang="ru">без звука</td><td class="ok">Passed</td><td>Zerus transcript</td></tr>`).join("")}
</tbody></table>
<p class="note">Each connection received the same WAV and the label <code>[Voice message]</code> in a fresh conversation. The answer appeared only in the audio. The two Routim answers mean “no sound”. All three returned the expected answer to a separate typed request.</p>
<p class="note">These are saved results from the matched test. In an earlier trial native Codex misheard a different word while preserving the number. Keep the original recording available in Activity.</p>
<details>
<summary>Terminal demo / one conversation, three turns</summary>
<p>${escape(version)} / ${escape(model)}. A real Codex terminal and a second App Server client shared a private socket. The local test server supplied the three replies below. Opening this file makes no model requests.</p>
<pre>${escape(excerpt.replace(/\n{3,}/g, "\n\n"))}</pre>
<p>The second turn matched the client ID and original WAV. ${retained ? "The following typed request also carried the original audio in its context." : "The following typed request did not include the original audio."}</p>
<small>Sample SHA-256 prefix <code>${fingerprint}</code></small>
</details>
</main></html>`;
}
