"""Display isolation checks that run without X11, Pillow or the player."""

import importlib.util
import io
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch


SPEC = importlib.util.spec_from_file_location(
    "manual_screens", Path(__file__).with_name("capture-manual-screens.py"))
screens = importlib.util.module_from_spec(SPEC)
with patch.dict(sys.modules, {"PIL": Mock()}):
    SPEC.loader.exec_module(screens)


class DisplayTests(unittest.TestCase):
    def server(self, reply, status=None, ready=True):
        popen = self.enterContext(patch.object(screens.subprocess, "Popen"))
        server = popen.return_value.__enter__.return_value
        server.stdout = io.BytesIO(reply)
        server.poll.return_value = status
        self.enterContext(patch.object(screens.select, "select",
                                       return_value=([server.stdout] if ready else [], [], [])))
        return popen, server

    def test_uses_the_display_reserved_by_xvfb(self):
        popen, server = self.server(b"123\n")
        with screens.screen() as display:
            self.assertEqual(display, ":123")
            command = popen.call_args.args[0]
            self.assertEqual(command[command.index("-displayfd") + 1], "1")
        server.terminate.assert_called_once()

    def test_never_uses_an_existing_display_if_xvfb_fails(self):
        for reply, status, ready in [(b"", 1, True), (b"81\n", 1, True),
                                     (b":0\n", None, True), (b"", None, False)]:
            with self.subTest(reply=reply, status=status, ready=ready):
                _, server = self.server(reply, status, ready)
                with self.assertRaises(RuntimeError), screens.screen():
                    self.fail("unexpected display")
                server.terminate.assert_called_once()

    def test_player_and_capture_use_only_the_private_display(self):
        desktop = {"DISPLAY": ":0", "WAYLAND_DISPLAY": "wayland-0", "WAYLAND_SOCKET": "8"}
        with patch.dict(os.environ, desktop), patch.object(screens.time, "sleep"), \
                patch.object(screens.subprocess, "Popen") as popen, \
                patch.object(screens.subprocess, "run", return_value=Mock(stdout="4321\n")) as run, \
                tempfile.TemporaryDirectory() as folder:
            with screens.player(":123", Path(folder)) as app:
                run.return_value = Mock(stdout=b"png")
                app.shot()
            for call in [popen.call_args, *run.call_args_list]:
                environment = call.kwargs["env"]
                self.assertEqual(environment["DISPLAY"], ":123")
                self.assertNotIn("WAYLAND_DISPLAY", environment)
                self.assertNotIn("WAYLAND_SOCKET", environment)
            self.assertEqual(run.call_args.args[0], ["import", "-window", "4321", "png:-"])
            self.assertEqual(os.environ["WAYLAND_DISPLAY"], "wayland-0")
            popen.return_value.terminate.assert_called_once()
