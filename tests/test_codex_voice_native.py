"""Real terminal, App Server, hooks and voice worker with isolated synthetic accounts."""
import base64
import json
import os
import subprocess
import time
import uuid

import test_codex_input_native as native
from test_pause import HGS


# The loopback server must stay keyless. Only the metadata returned to the
# host is synthetic. The agent still owns the terminal, history and tool I/O.
MODEL_FIXTURE = r'''
import json, os, sys
if sys.argv[1:2] == ["app-server"]:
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
'''


class VoiceTerminal(native.StartupFixture):
    def voice(self, **payload):
        record = self.binding(self.name)
        request = dict(expected_run_id=self.run_id, expected_conversation_id=record['conversation_id'],
                       request_id=str(uuid.uuid4()))
        request.update(payload)
        result = subprocess.run([str(HGS), "voice", self.name, "--json"], env=self.env,
                                input=json.dumps(request), text=True, capture_output=True, timeout=15)
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def test_terminal_and_audio_share_one_thread(self):
        path = self.native_home / "config.toml"
        path.write_text(path.read_text().replace("gpt-6.1-sol", "gpt-6.3-astra"))
        binary = str((self.bin / 'codex').resolve())
        (self.bin / 'codex').unlink()
        self.script('codex', '#!/usr/bin/env python3\nbinary=' + repr(binary) + '\n' + MODEL_FIXTURE)
        self.assertFalse(json.loads(self.hgs("voice", "codex-direct", "status"))["codex_direct"])
        self.hgs("voice", "codex-direct", "enable")
        native.NativeCodexStartup.test_explicit_native_hook_trust_then_first_turn(self)
        self.assertIn("codex_voice",self.binding(self.name))
        profiles = self.voice(action="profiles")
        self.assertIn("direct",profiles)
        # Hold a single test worker through teardown. This prevents detached
        # service activation in the fixture.
        worker = subprocess.Popen([str(HGS), "voice", "worker"],env=self.env)
        try:
            self.until("worker", lambda: (self.root / "state/voice/worker.lock").exists())
            time.sleep(.1)
            pcm = b"\x04\x00" * 16000
            message = str(uuid.uuid4())
            submit = dict(action="submit", speech=profiles["direct"], request_id=message,
                          audio=dict(format="pcm_s16le",sample_rate=16000,channels=1,
                                     data_base64=base64.b64encode(pcm).decode()))
            self.voice(**submit)
            self.voice(**submit)
            def receipt():
                voice = self.voice(action="status",message_id=message)["message"]
                if voice["state"] in ("failed","uncertain"):
                    self.fail(str(voice))
                return voice if voice["state"]=="submitted" else None
            voice = self.until("native audio receipt",receipt)
            self.assertTrue(voice["direct_audio"])
            self.assertNotIn("transcript", voice)
            self.assertIn("provider_message_id",voice["native_binding"])
            clips = [part["audio_url"] for r in self.server.raw_requests for part in
                     [i for i in r["input"] if i.get("role")=="user"][-1]["content"]
                     if part["type"]=="input_audio"]
            self.assertEqual(len(clips),1)
            self.assertEqual(base64.b64decode(clips[0].split(",")[1])[44:],pcm)
            self.until("voice in terminal",lambda: "[Voice message]" in self.screen())
        finally:
            worker.terminate()
            worker.wait(timeout=10)
