import io, json, os, shutil, subprocess, sys, tempfile, time, unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))
import interchange
from redact import redact

# Fake keys are joined here so secret scanners don't flag this file.
KEYS = ["sk-" + "ant-api03-" + "a1B2" * 8, "gh" + "p_" + "a1B2" * 9, "AK" + "IA" + "ABCD1234" * 2,
        "eyJ" + "hbGciOiJI" + ".eyJzdWIiOiIx" + ".abcDEF123", "sk" + "_live_" + "a1B2" * 6,
        "-----BEGIN RSA " + "PRIVATE KEY-----\nMIIabc\n-----END RSA " + "PRIVATE KEY-----"]


def transcript(folder, text="hello"):
    p = Path(folder) / "abc-123.jsonl"
    rows = [{"type": "user", "timestamp": "2026-01-02T10:00:00Z", "message": {"role": "user", "content": text}},
            {"type": "assistant", "message": {"content": [{"type": "thinking", "thinking": "PRIVATE-THOUGHT"},
                                                          {"type": "text", "text": "Sure"},
                                                          {"type": "tool_use", "input": {"x": "TOOL-IN"}}]}},
            {"type": "user", "message": {"content": [{"type": "tool_result", "content": "TOOL-OUT"}]}},
            {"type": "attachment", "attachment": {"type": "queued_command", "origin": {"kind": "human"},
                                                  "prompt": [{"type": "text", "text": "One more thing"}]}},
            {"type": "attachment", "attachment": {"type": "queued_command", "origin": {"kind": "peer"}, "prompt": "NOISE"}},
            {"type": "user", "message": {"content": [{"type": "text", "text": "<system-reminder>NOISE</system-reminder>"}]}}]
    p.write_text("\n".join(map(json.dumps, rows)) + '\n{"type": "us')
    return p


class Redaction(unittest.TestCase):
    def test_known_keys(self):
        for k in KEYS:
            out, n = redact(f"use {k} please")
            self.assertEqual((out, n), ("use [removed] please", 1))

    def test_assignments(self):
        for text, secret in [('DB_PASSWORD=hunter22', "hunter22"), ('"api_key": "abc def 1"', "abc def"),
                             ("Authorization: Bearer abcdef0123456789xyz", "abcdef0123"),
                             ("postgres://bob:s3cret@db/x", "s3cret"), ("password: 'my pass, word'", "word'")]:
            self.assertNotIn(secret, redact(text)[0], text)

    def test_ordinary_text_is_kept(self):
        for t in ["Judge cost per token, not per call", "https://example.com/a:b", "The password policy is weak",
                  "Basic ideas about secret gardens"]:
            self.assertEqual(redact(t), (t, 0))


class Collect(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp(); self.addCleanup(shutil.rmtree, self.d)

    def test_only_conversation_is_saved(self):
        path, n = interchange.save_chat(transcript(self.d, "my key " + KEYS[0]), self.d)
        text = path.read_text()
        self.assertEqual(path.name, "2026-01-02-abc-123.md")
        self.assertEqual(n, 1)
        self.assertIn("Sure", text)
        self.assertIn("## You\n\nOne more thing", text)
        for hidden in ["TOOL", "PRIVATE-THOUGHT", "NOISE", KEYS[0]]:
            self.assertNotIn(hidden, text)

    def run_hook(self, **env):
        t = transcript(self.d)
        base = {k: v for k, v in os.environ.items() if k not in ("INTERCHANGE_ARCHIVE", "CLAUDE_PLUGIN_OPTION_ARCHIVE_DIR")}
        began = time.time()
        r = subprocess.run([sys.executable, ROOT / "hooks/save_chat.py"], input=json.dumps({"transcript_path": str(t)}),
                           text=True, env={**base, **env}, capture_output=True)
        self.assertEqual((r.returncode, r.stderr), (0, ""))
        self.assertLess(time.time() - began, 1.5)

    def test_hook_saves_in_background(self):
        out = Path(self.d) / "archive"
        self.run_hook(CLAUDE_PLUGIN_OPTION_ARCHIVE_DIR=str(out))
        for _ in range(50):
            if list(out.rglob("*.md")): return
            time.sleep(.1)
        self.fail("chat was not saved")

    def test_hook_does_nothing_until_set_up(self):
        self.run_hook(); time.sleep(.5)
        self.assertEqual([p.name for p in Path(self.d).iterdir()], ["abc-123.jsonl"])


class Maps(unittest.TestCase):
    def setUp(self):
        self.d = Path(tempfile.mkdtemp()) / "m"; shutil.copytree(ROOT / "examples", self.d)
        self.addCleanup(shutil.rmtree, self.d.parent)

    def problem(self):
        with self.assertRaises(interchange.MapError) as c:
            interchange.build(self.d)
        return str(c.exception)

    def edit(self, name, old, new):
        p = self.d / "stations" / name; s = p.read_text(); assert old in s; p.write_text(s.replace(old, new))

    def test_example(self):
        _, data = interchange.build(self.d)
        s = {x["id"]: x for x in data["stations"]}
        self.assertEqual(s["notice-early"]["lines"], [0, 1])
        self.assertEqual(s["short-rides"]["walks"][0]["to"], "water-less")  # works both ways
        for line in data["lines"]:
            for (a, b), (c, d) in zip(line["path"], line["path"][1:]):
                self.assertTrue(a == c or b == d or abs(a - c) == abs(b - d))

    def test_walk_rules(self):
        self.edit("water-less.md", "walk: short-rides |", "walk: north-wall |")
        self.assertIn("same line", self.problem())
        self.edit("water-less.md", "walk: north-wall | Both ask how little is enough.", "walk: short-rides")
        self.assertIn("needs a reason", self.problem())
        self.edit("water-less.md", "walk: short-rides", "\n".join(f"walk: {i} | x" for i in ("short-rides", "cold-open", "one-question")))
        self.assertIn("limit is 2", self.problem())

    def test_page_cannot_be_broken_by_text(self):
        self.edit("cold-open.md", "Listeners left", "</script><script>alert(1)</script> Listeners left")
        self.assertNotIn("<script>alert", interchange.build(self.d)[0])
        self.edit("cold-open.md", "source:", "link: javascript:alert(1)\nsource:")
        self.assertIn("must start with http", self.problem())

    def test_cli_reports_problems(self):
        (self.d / "map.json").unlink(); err = io.StringIO()
        with redirect_stderr(err), redirect_stdout(io.StringIO()):
            self.assertEqual(interchange.main(["check", str(self.d)]), 1)
        self.assertIn("No map.json", err.getvalue())


if __name__ == "__main__":
    unittest.main()
