"""Use synthetic files to verify the oracle, never as evidence of native input."""
import json
from pathlib import Path
import runpy
import tempfile
import unittest


ORACLE = runpy.run_path(str(Path(__file__).with_name("verify-playback-preference-trace.py")))


class PreferenceTrace(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        for name, connections, cache, _ in ORACLE["STEPS"]:
            self.save(name, ORACLE["profile"](connections, cache))

    def save(self, name, facts, **kwargs):
        (self.directory / f"{name}.json").write_text(json.dumps(facts, **kwargs), encoding="utf-8")

    def verify(self):
        ORACLE["verify"](self.directory)

    def test_full_ordered_trace_with_restart_step(self):
        self.verify()

    def seek_snapshots(self):
        for name, seek, _ in ORACLE["SEEK_STEPS"]:
            self.save(name, ORACLE["profile"](12, 98, seek))

    def test_seek_oracle_is_explicit_and_requires_all_steps(self):
        self.verify()
        with self.assertRaisesRegex(ValueError, "seek-home: missing"):
            ORACLE["verify"](self.directory, also_seek=True)
        self.seek_snapshots()
        ORACLE["verify"](self.directory, also_seek=True)

    def test_seek_boundary_must_preserve_original_bytes(self):
        self.seek_snapshots()
        self.save("seek-raise-at-max", ORACLE["profile"](12, 98, 60), indent=2)
        with self.assertRaisesRegex(ValueError, "seek-raise-at-max: expected original bytes"):
            ORACLE["verify"](self.directory, also_seek=True)

    def test_seek_restart_must_continue_from_the_saved_value(self):
        self.seek_snapshots()
        self.save("seek-restart-down", ORACLE["profile"](12, 98, 14))
        with self.assertRaisesRegex(ValueError, "seek-restart-down: invalid preferences"):
            ORACLE["verify"](self.directory, also_seek=True)

    def test_equivalent_noop_rewrite_is_not_pass(self):
        self.save("cache-minus-legacy", ORACLE["profile"](16, 1), indent=2)
        with self.assertRaisesRegex(ValueError, "cache-minus-legacy: expected original bytes"):
            self.verify()

    def test_restart_must_apply_input_to_the_restored_value(self):
        self.save("restart-cache-down", ORACLE["profile"](12, 9))
        with self.assertRaisesRegex(ValueError, "restart-cache-down: invalid preferences"):
            self.verify()

    def test_unrelated_preference_change_is_rejected(self):
        altered = ORACLE["profile"](12, 2)
        altered["playback"]["quality"] = 1080
        self.save("cache-plus", altered)
        with self.assertRaisesRegex(ValueError, "cache-plus: invalid preferences"):
            self.verify()

    def capture_trace(self, replace_at=None):
        source = self.directory / "source.json"
        for name, connections, cache, unchanged in ORACLE["STEPS"]:
            dest = self.directory / f"{name}.json"
            desired = dest.read_bytes()
            dest.unlink()
            if not unchanged:
                source.write_bytes(desired)
            elif name == replace_at:
                replacement = self.directory / "replacement.json"
                replacement.write_bytes(desired)
                replacement.replace(source)
            ORACLE["capture"](source, dest)

    def test_stamped_trace_detects_a_byte_identical_replace(self):
        self.capture_trace(replace_at="cache-minus-legacy")
        self.verify()
        with self.assertRaisesRegex(ValueError, "cache-minus-legacy: same bytes.*metadata changed"):
            ORACLE["verify"](self.directory, require_stamps=True)

    def test_stamped_trace_accepts_untouched_original_and_checks_binding(self):
        self.capture_trace()
        ORACLE["verify"](self.directory, require_stamps=True)
        stamp_path = self.directory / "cache-end.stamp.json"
        stamp = json.loads(stamp_path.read_text(encoding="utf-8"))
        stamp["sha256"] = "0" * 64
        stamp_path.write_text(json.dumps(stamp), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "cache-end: snapshot stamp does not match"):
            ORACLE["verify"](self.directory, require_stamps=True)

    def test_missing_duplicate_and_wrong_type_never_pass(self):
        name = "cache-end"
        path = self.directory / f"{name}.json"
        previous = path.read_text(encoding="utf-8")
        path.write_text('{"version":2,' + previous[1:], encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "cache-end: duplicate JSON key"):
            self.verify()
        bad = ORACLE["profile"](12, 100)
        bad["version"] = True
        self.save(name, bad)
        with self.assertRaisesRegex(ValueError, "cache-end: invalid preferences"):
            self.verify()
        path.unlink()
        with self.assertRaisesRegex(ValueError, "cache-end: missing regular snapshot"):
            self.verify()


if __name__ == "__main__":
    unittest.main()
