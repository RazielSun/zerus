#!/usr/bin/env python3
"""`hgs switch`: a new session on another agent or account studies the old one's work."""
import json
import subprocess
import unittest

import test_fork
import test_pause


class Switch(test_fork.Base):
    def start(self, *args):
        # A fake's SessionStart hook may still run as the session's child.
        name = super().start(*args)
        self.wait(lambda: not json.loads(self.hgs('inspect', name)).get('process_work', {}).get('count'))
        return name

    def switch(self, name, *args, rc=0):
        result = subprocess.run([str(test_pause.HGS), 'switch', name, *args], env=self.env,
                                text=True, capture_output=True, timeout=90)
        self.assertEqual(result.returncode, rc, result.stdout + result.stderr)
        return result

    def launches(self, agent=None):
        path = self.root / 'argv.jsonl'
        rows = [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []
        return [row for row in rows if agent is None or row['agent'] == agent]

    def prompt(self, agent):
        self.wait(lambda: self.launches(agent))
        argv = self.launches(agent)[-1]['argv']
        return next(arg for arg in argv if arg.startswith('You continue the work'))

    def archives(self):
        return {path.stem: json.loads(path.read_text()) for path in (self.root / 'state/archives').glob('*.json')}

    def test_switch_starts_the_new_agent_with_the_study_prompt_and_archives_the_old(self):
        name = self.start('claude', 'one')
        record = self.binding(name)
        out = self.switch(name, '--agent', 'kimi').stdout
        self.assertIn('hgs: switched claude/p/one to kimi/p/one', out)
        [(archive, archived)] = self.archives().items()
        self.assertEqual((archived['name'], archived['conversation_id']), (name, record['conversation_id']))
        self.assertFalse(self.binding(name))
        self.wait(lambda: self.binding('kimi/p/one').get('conversation_id'))
        prompt = self.prompt('kimi')
        self.assertIn('Zerus session claude/p/one', prompt)
        self.assertIn(f"hgs inspect 'claude/p/one' --archive {archive} | jq", prompt)
        self.assertIn(record['transcript'], prompt)
        self.assertIn('git status', prompt)

    def test_keep_leaves_the_old_session_running(self):
        name = self.start('claude', 'kept')
        pid = self.binding(name)['pid']
        self.switch(name, '--agent', 'codex', '--keep')
        self.assertEqual(self.binding(name)['pid'], pid)
        self.assertEqual(self.archives(), {})
        self.wait(lambda: self.binding('codex/p/kept').get('conversation_id'))
        self.assertIn("hgs inspect 'claude/p/kept' | jq", self.prompt('codex'))

    def test_same_agent_same_name_takes_the_freed_name(self):
        self.hgs('account', 'add', 'next', '--provider', 'claude')
        name = self.start('claude', 'same')
        old = self.binding(name)
        self.switch(name, '--agent', 'claude', '--account', 'next')
        self.wait(lambda: self.binding(name).get('run_id') not in (None, old['run_id'])
                  and self.binding(name).get('conversation_id'))
        new = self.binding(name)
        self.assertNotEqual(new['session_id'], old['session_id'])
        self.assertEqual(new['agent_home'], str(self.root / 'cfg/accounts/next'))
        self.assertEqual([a['name'] for a in self.archives().values()], [name])

    def test_a_custom_name(self):
        name = self.start('claude', 'old')
        self.switch(name, '--agent', 'kimi', '-n', 'fresh-start')
        self.wait(lambda: self.binding('kimi/p/fresh-start').get('conversation_id'))

    def test_a_busy_session_is_not_switched(self):
        name = self.start('claude', 'busy')
        self.send_event(name, 'UserPromptSubmit', prompt='working on it')
        launches = self.launches()
        self.assertIn('busy', self.switch(name, '--agent', 'kimi', rc=1).stderr)
        self.assertTrue(self.binding(name))
        self.assertEqual((self.archives(), self.launches()), ({}, launches))

    def test_a_taken_name_is_refused_before_anything_changes(self):
        self.start('kimi', 'taken')
        name = self.start('claude', 'taken')
        launches = self.launches()
        self.assertIn('already uses this name', self.switch(name, '--agent', 'kimi', rc=1).stderr)
        self.assertTrue(self.binding(name))
        self.assertEqual((self.archives(), self.launches()), ({}, launches))
        self.assertIn('choose another name', self.switch(name, '--agent', 'claude', '--keep', rc=1).stderr)

    def test_requests_name_an_agent(self):
        name = self.start('claude', 'usage')
        self.assertIn('usage: hgs switch', self.switch(name, rc=1).stderr)
        self.assertIn('Claude, Codex or Kimi', self.switch(name, '--agent', 'dsh', rc=1).stderr)
        self.assertIn('changed', self.switch(name, '--agent', 'kimi', '--expected-run-id', 'other', rc=1).stderr)
        self.assertIn('Unknown account', self.switch(name, '--agent', 'kimi', '--account', 'missing', rc=1).stderr)
        self.assertTrue(self.binding(name))
        self.assertEqual(self.archives(), {})


if __name__ == '__main__':
    unittest.main()
