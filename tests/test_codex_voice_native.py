"""Real terminal, App Server, hooks and voice worker with isolated synthetic accounts."""

import base64
from contextlib import contextmanager
import json
import os
import subprocess
import sys
import unittest
import time
import uuid

import test_codex_input_native as native
from test_pause import HGS


# The loopback server must stay keyless. Only the metadata returned to the
# host is synthetic. The agent still owns the terminal, history and tool I/O.
MODEL_FIXTURE = r"""
import json, os, sys
if sys.argv[1:2] == ["app-server"]:
    sys.argv.extend(["-c", 'model_provider="fixture"'])
    reader, writer = os.pipe()
    if not os.fork():
        os.close(writer)
        for line in os.fdopen(reader):
            value = json.loads(line)
            reply = value.get("result") or {}
            if "account" in reply and "requiresOpenaiAuth" in reply:
                reply.update(account={"type":"chatgpt","email":"speaker@example.invalid","planType":"pro"},userId="fixture")
            if "defaultProviderId" in reply:
                reply["defaultProviderId"]="openai"
                reply["data"]=[{"id":"openai","name":"OpenAI","baseUrl":None,"canEdit":False,"settings":{"type":"openai"}}]
            if "config" in reply and "origins" in reply:
                reply["config"]["model_provider"]=None
            if reply.get("modelProvider")=="fixture" and "thread" in reply:
                reply["modelProvider"]="openai"
                reply["thread"]["modelProvider"]="openai"
            print(json.dumps(value),flush=True)
        sys.exit(0)
    os.close(reader)
    os.dup2(writer,1)
    os.close(writer)
os.execv(binary, [binary,*sys.argv[1:]])
"""


@unittest.skipUnless(sys.platform in ("linux", "darwin"), "Unix Codex audio preview")
class VoiceTerminal(native.StartupFixture):
    def voice(self, **payload):
        record = self.binding(self.name)
        request = dict(
            expected_run_id=self.run_id,
            expected_conversation_id=record.get("conversation_id") or "",
            request_id=str(uuid.uuid4()),
        )
        request.update(payload)
        result = subprocess.run(
            [str(HGS), "voice", self.name, "--json"],
            env=self.env,
            input=json.dumps(request),
            text=True,
            capture_output=True,
            timeout=15,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def test_custom_provider_keeps_ordinary_terminal(self):
        self.hgs("voice", "codex-direct", "enable")
        native.NativeCodexStartup.test_explicit_native_hook_trust_then_first_turn(self)
        self.assertNotIn("codex_voice", self.binding(self.name))
        self.assertNotIn("direct", self.voice(action="profiles"))

    def enable_direct_fixture(self):
        path = self.native_home / "config.toml"
        path.write_text(
            path.read_text().replace("gpt-6.1-sol", "gpt-6.3-astra").replace('model_provider="fixture"', "")
        )
        binary = str((self.bin / "codex").resolve())
        (self.bin / "codex").unlink()
        self.script("codex", "#!/usr/bin/env python3\nbinary=" + repr(binary) + "\n" + MODEL_FIXTURE)
        self.assertFalse(json.loads(self.hgs("voice", "codex-direct", "status"))["codex_direct"])
        self.hgs("voice", "codex-direct", "enable")

    def test_terminal_and_audio_share_one_thread(self):
        self.enable_direct_fixture()
        native.NativeCodexStartup.test_explicit_native_hook_trust_then_first_turn(self)
        self.assertIn("codex_voice", self.binding(self.name))
        profiles = self.voice(action="profiles")
        self.assertIn("direct", profiles)
        with self.voice_worker():
            pcm = b"\x04\x00" * 16000
            message = str(uuid.uuid4())
            submit = dict(
                action="submit",
                speech=profiles["direct"],
                request_id=message,
                audio=dict(
                    format="pcm_s16le",
                    sample_rate=16000,
                    channels=1,
                    data_base64=base64.b64encode(pcm).decode(),
                ),
            )
            # A real unsent edit in the native terminal fences the dispatcher.
            self.t("send-keys", "-t", self.name, "-l", "UNSENT_DRAFT")
            self.until("draft", lambda: "UNSENT_DRAFT" in self.screen())

            def status():
                return self.voice(action="status", message_id=message)["message"]

            self.voice(**submit)
            time.sleep(2.4)
            self.assertIn("UNSENT_DRAFT", self.screen())
            self.assertEqual(status()["state"], "waiting_agent")
            self.assertEqual(self.voice(action="cancel", message_id=message)["message"]["state"], "cancelled")
            self.t("send-keys", "-t", self.name, "C-u")
            self.until("draft removed", lambda: "UNSENT_DRAFT" not in self.screen())
            message = str(uuid.uuid4())
            submit.update(request_id=message)
            self.voice(**submit)
            self.voice(**submit)

            def receipt():
                voice = self.voice(action="status", message_id=message)["message"]
                if voice["state"] in ("failed", "uncertain"):
                    self.fail(str(voice))
                return voice if voice["state"] == "submitted" else None

            voice = self.until("native audio receipt", receipt)
            self.assertTrue(voice["direct_audio"])
            self.assertNotIn("transcript", voice)
            self.assertIn("provider_message_id", voice["native_binding"])

            def active_clips():
                return [
                    part["audio_url"]
                    for r in self.server.raw_requests
                    for part in [i for i in r["input"] if i.get("role") == "user"][-1]["content"]
                    if part["type"] == "input_audio"
                ]

            self.until("active audio turn", active_clips)
            clips = active_clips()
            self.assertEqual(len(clips), 1)
            self.assertEqual(base64.b64decode(clips[0].split(",")[1])[44:], pcm)
            self.until("voice in terminal", lambda: "[Voice message]" in self.screen())
            current = self.inspect()
            turns = [
                event["codex_activity_turn"]
                for event in current["message_events"]
                if event.get("message_text") == "[Voice message]"
            ]
            self.assertEqual(turns, [voice["native_binding"]["turn_id"]])
            self.t("send-keys", "-t", self.name, "-l", "AFTER_AUDIO")
            time.sleep(0.25)
            self.t("send-keys", "-t", self.name, "Enter")
            self.until("typed follow-up", lambda: self.turn_completed("AFTER_AUDIO"))
            self.assertEqual(self.voice(**submit)["message"]["state"], "submitted")
            self.assertEqual(active_clips(), clips)
            self.hgs("voice", "codex-direct", "disable")
            self.assertNotIn("direct", self.voice(action="profiles"))
            self.assertEqual(self.voice(**submit)["message"]["state"], "submitted")
            submit.update(request_id=str(uuid.uuid4()))
            self.assertEqual(self.voice(**submit)["rejection"]["code"], "route_unavailable")

    @contextmanager
    def voice_worker(self):
        # Hold a single test worker through teardown. This prevents detached
        # service activation in the fixture.
        worker = subprocess.Popen([str(HGS), "voice", "worker"], env=self.env)
        try:

            def running():
                import fcntl

                try:
                    with (self.root / "state/voice/worker.lock").open("rb") as lock:
                        fcntl.flock(lock, fcntl.LOCK_SH | fcntl.LOCK_NB)
                except FileNotFoundError:
                    return False
                except BlockingIOError:
                    return True
                return False

            self.until("worker", running)
            yield
        finally:
            worker.terminate()
            worker.wait(timeout=10)

    def first_voice(self, direct):
        self.launch_with_hook_trust()
        self.until("ready first prompt", lambda: self.inspect().get("first_voice_can_send"))
        session = self.binding(self.name)["session_id"]
        first = dict(first_session_id=session, expected_conversation_id="")
        profiles = self.voice(action="profiles", **first)
        self.assertIn("voice_first_v1", profiles["features"])
        if direct:
            self.assertIn("direct", profiles)
            speech = profiles["direct"]
        else:
            computer = json.loads(self.hgs("swarm", "__mobile-peer-identity", "--json"))
            speech = dict(machine_id=computer["machine_id"], profile_id="fixture")
        message = str(uuid.uuid4())
        pcm = b"\x04\x00" * 16000
        submit = dict(
            **first, action="submit", request_id=message, speech=speech,
            audio=dict(format="pcm_s16le", sample_rate=16000, channels=1,
                       data_base64=base64.b64encode(pcm).decode()),
        )
        with self.voice_worker():
            accepted = self.voice(**submit)["message"]
            self.assertEqual(accepted["conversation_id"], "")
            self.assertEqual(accepted["first_session_id"], session)
            self.voice(**submit)
            conversation = self.until("native first voice turn",
                                      lambda: self.binding(self.name).get("conversation_id"))

            def delivered():
                reply = self.voice(action="status", message_id=message, **first)["message"]
                if reply["state"] in ("failed", "uncertain"):
                    self.fail(str(reply))
                return reply if reply["state"] == "submitted" else None

            result = self.until("bound recording", delivered)
            self.assertEqual(result["conversation_id"], conversation)
            self.assertEqual(self.voice(action="status", message_id=message)["message"]["state"], "submitted")
            self.assertEqual(self.voice(**submit)["message"]["state"], "submitted")
            rows = self.inspect()["voice_messages"]
            self.assertEqual([row["message_id"] for row in rows], [message])
            self.assertEqual(rows[0]["voice"]["conversation_id"], conversation)
            if direct:
                self.assertTrue(result["direct_audio"])
                self.assertIn("provider_message_id", result["native_binding"])
                self.until("audio at model", lambda: self.server.raw_requests)
                clips = [part["audio_url"] for req in self.server.raw_requests
                         for item in req["input"] if item.get("role") == "user"
                         for part in item["content"] if part["type"] == "input_audio"]
                self.assertEqual([base64.b64decode(clip.split(",")[1])[44:] for clip in clips], [pcm])
            else:
                self.assertEqual(result["transcript"], "First voice fixture")
                self.assertEqual(sum(r["texts"][-1:] == ["First voice fixture"]
                                     for r in self.server.requests), 1)

    def test_direct_audio_as_first_message(self):
        self.enable_direct_fixture()
        self.first_voice(True)

    def test_recognized_voice_as_first_message(self):
        import threading
        from test_speech import Server, load

        config = self.root / "cfg"
        config.mkdir(exist_ok=True)
        settings = config / "speech.json"
        settings.write_text(json.dumps({"schema": 1, "state_dir": str(self.root / "asr"),
            "profiles": [{"id": "fixture", "name": "Fixture", "adapter": "fixture",
                          "model": "fixture", "language": "en", "text": "First voice fixture"}]}))
        with Server(load(settings), test_mode=True) as server:
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            try:
                self.first_voice(False)
            finally:
                server.shutdown()
                thread.join(timeout=5)
