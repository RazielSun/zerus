"""A waiting hook may start tmux, but must query it only under the state lock."""
import os
import sys
import unittest

import test_pause as fixtures


@unittest.skipUnless(sys.platform in ("linux", "darwin") and not fixtures.LEGACY_STATE, "Unix Rust hooks")
class WaitingHook(fixtures.Harness):
    def run_contended(self, change=None, *, fault=None, expect_request=True):
        import fcntl

        # A receipt after the synchronous real hook lets the negative cases
        # distinguish a refused event from an event that has not run yet.
        agent = (self.bin / "codex").read_text()
        self.script("codex", agent.replace(
            '    elif line.strip() == "bench-tool-stop":',
            '        (home / "returned").touch()\n    elif line.strip() == "bench-tool-stop":'))
        name = self.start("codex")
        before = self.binding(name)
        original = (self.bin / "tmux").read_text()
        self.script("tmux", """#!/bin/sh
if [ "$1 $2 $3" = "-N source-file -" ]; then
    touch "$HOME/waiting"
    cat > "$HOME/request.tmp"
    mv "$HOME/request.tmp" "$HOME/request"
    if [ -e "$HOME/reject" ]; then exit 1; fi
    if [ -e "$HOME/extra" ]; then echo unexpected >&2; fi
    if [ -e "$HOME/oversize" ]; then head -c 4097 /dev/zero; exit 0; fi
    exec < "$HOME/request"
elif [ "$1 $2" = "list-panes -s" ]; then
    touch "$HOME/direct"
fi
""" + original)
        if fault:
            (self.root / fault).touch()
        with (self.root / "state/.lock").open("a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            self.t("send-keys", "-t", "=" + name + ":", "bench-tool-start", "Enter")
            self.wait((self.root / "waiting").exists)
            if change:
                change(name, before)
            self.assertFalse((self.root / "request").exists())
        self.wait((self.root / "returned").exists)
        request = self.root / "request"
        if not expect_request:
            self.assertFalse(request.exists() and request.read_bytes())
            self.assertTrue((self.root / "direct").exists())
            return self.binding(name)
        line = request.read_text()
        self.assertEqual(len(line.splitlines()), 1)
        self.assertTrue(line.startswith(f"list-panes -s -t '{before['pane']}' -F '"))
        self.assertNotIn(name, line)
        return self.binding(name)

    def test_waiter_queries_the_singleton_under_lock(self):
        record = self.run_contended()
        self.assertFalse((self.root / "direct").exists())
        self.assertIn("bench", record["active_tools"])

    def test_rejected_client_repeats_the_normal_locked_read(self):
        record = self.run_contended(fault="reject")
        self.assertTrue((self.root / "direct").exists())
        self.assertIn("bench", record["active_tools"])

    def test_diagnostic_with_valid_reply_forces_direct_read(self):
        record = self.run_contended(fault="extra")
        self.assertTrue((self.root / "direct").exists())
        self.assertIn("bench", record["active_tools"])

    def test_oversized_reply_forces_direct_read(self):
        record = self.run_contended(fault="oversize")
        self.assertTrue((self.root / "direct").exists())
        self.assertIn("bench", record["active_tools"])

    def test_run_changed_while_waiting_is_not_admitted(self):
        def replace_marker(name, row):
            self.t("set-option", "-p", "-t", row["pane"], "@hgs_run", "different")

        record = self.run_contended(replace_marker)
        self.assertNotIn("bench", record.get("active_tools", {}))

    def test_extra_window_while_waiting_is_not_admitted(self):
        def extra_window(name, row):
            self.t("new-window", "-d", "-t", "=" + name + ":", "sleep 30")

        record = self.run_contended(extra_window)
        self.assertNotIn("bench", record.get("active_tools", {}))

    def test_terminal_renamed_while_waiting_is_not_admitted(self):
        def rename(name, row):
            self.t("rename-session", "-t", "=" + name, "other")

        record = self.run_contended(rename)
        self.assertNotIn("bench", record.get("active_tools", {}))

    def test_socket_redirect_discards_the_waiting_client(self):
        def redirect(name, row):
            # Keep the fixture server reachable at the same path for the
            # normal direct read. Its original socket entry has moved.
            moved = self.root / "moved.sock"
            os.rename(self.socket, moved)
            os.symlink(moved, self.socket)

        record = self.run_contended(redirect, expect_request=False)
        self.assertIn("bench", record["active_tools"])
