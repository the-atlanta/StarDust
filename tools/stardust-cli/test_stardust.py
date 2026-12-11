"""Unit tests for stardust.py argument parsing and output shape.

Run:  python3 -m unittest test_stardust -v
(grpcio is not needed: stubs are faked via the injectable `stubs` arg,
except the import-time grpc error path which is not exercised here.)
"""

import io
import types
import unittest
from contextlib import redirect_stdout

import stardust


class FakePb:
    LAUNCHER_VARIANT_MACOS = 1
    LAUNCHER_VARIANT_GPUI = 2
    LAUNCHER_VARIANT_UNSPECIFIED = 0

    class Empty:
        pass

    class LaunchLauncherRequest:
        def __init__(self, variant=0):
            self.variant = variant

    class SwitchLauncherRequest:
        def __init__(self, variant=0, force=False):
            self.variant, self.force = variant, force

    class KillLauncherRequest:
        def __init__(self, force=False):
            self.force = force

    class GetLauncherStateRequest:
        pass


def ns(**kw):
    return types.SimpleNamespace(**kw)


class FakeStubs:
    def __init__(self):
        self.calls = []

    def CoreServiceStub(self, channel):
        calls = self.calls

        class Core:
            def GetVersion(self, req, timeout=None):
                calls.append(("version", timeout))
                return ns(core="9.9", protocol="1", demo_mode=False)

            def Health(self, req, timeout=None):
                calls.append(("health", timeout))
                return ns(serving=True, safe_to_stop=True, active_operations=0,
                          game_running=False)

        return Core()

    def LauncherServiceStub(self, channel):
        calls = self.calls

        class Launcher:
            def LaunchLauncher(self, req, timeout=None):
                calls.append(("launch", req.variant, timeout))
                return ns(pid=111)

            def SwitchLauncher(self, req, timeout=None):
                calls.append(("switch", req.variant, req.force))
                return ns(pid=222, killed_previous=True)

            def GetLauncherState(self, req, timeout=None):
                return ns(alive=True, pid=222, variant=2, started_at_ms=5,
                          safe_to_stop=True)

            def KillLauncher(self, req, timeout=None):
                calls.append(("kill", req.force))
                return ns(killed=True)

        return Launcher()


def run(func, **args):
    args.setdefault("channel", None)
    buf = io.StringIO()
    with redirect_stdout(buf):
        rc = func(ns(**args), None, FakePb, FakeStubs())
    return rc, buf.getvalue()


class VariantParsingTest(unittest.TestCase):
    def test_aliases(self):
        self.assertEqual(stardust.variant_arg("macos"), "macos")
        self.assertEqual(stardust.variant_arg("Native"), "macos")
        self.assertEqual(stardust.variant_arg("legacy"), "gpui")
        self.assertEqual(stardust.variant_arg("GPUI"), "gpui")

    def test_unknown_rejected(self):
        with self.assertRaises(Exception):
            stardust.variant_arg("/bin/evil")


class CommandsTest(unittest.TestCase):
    def test_core_status_output(self):
        rc, out = run(stardust.cmd_core_status)
        self.assertEqual(rc, 0)
        self.assertIn("core=9.9", out)
        self.assertIn("safe_to_stop=true", out)

    def test_switch_passes_variant_and_force(self):
        stubs = FakeStubs()
        buf = io.StringIO()
        with redirect_stdout(buf):
            rc = stardust.cmd_launcher_switch(
                ns(channel=None, variant="gpui", force=True), None, FakePb, stubs)
        self.assertEqual(rc, 0)
        self.assertEqual(stubs.calls, [("switch", 2, True)])
        self.assertIn("killed_previous=true", buf.getvalue())

    def test_state_output(self):
        rc, out = run(stardust.cmd_launcher_state)
        self.assertEqual(rc, 0)
        self.assertIn("variant=gpui", out)


if __name__ == "__main__":
    unittest.main()
