#!/usr/bin/env python3
"""Deterministic QMP framing/error regression tests, no emulator required."""
import io
import json
import unittest
from qmp_client import QMPClient


GREETING = {"QMP": {"version": {"qemu": {"major": 9, "minor": 2, "micro": 0}}, "capabilities": []}}
EVENT = {"event": "RESET", "timestamp": {"seconds": 1, "microseconds": 0}}


class Transcript:
    def __init__(self, *messages):
        self.incoming = io.BytesIO(b"".join(
            item if isinstance(item, bytes) else json.dumps(item).encode()+b"\r\n"
            for item in messages))
        self.outgoing = io.BytesIO()

    def readline(self, size):
        return self.incoming.readline(size)

    def write(self, data):
        return self.outgoing.write(data)

    def flush(self):
        pass


class TestQMP(unittest.TestCase):
    def test_greeting_and_correlated_results_with_events(self):
        wire = Transcript(EVENT, GREETING, EVENT, {"return": {}, "id": 1},
                          EVENT, {"return": {"running": True}, "id": 2})
        client = QMPClient(wire)
        self.assertEqual(client.command("qmp_capabilities"), {})
        self.assertEqual(client.command("query-status", {}), {"running": True})
        self.assertEqual([json.loads(line) for line in wire.outgoing.getvalue().splitlines()],
                         [{"execute": "qmp_capabilities", "id": 1},
                          {"execute": "query-status", "arguments": {}, "id": 2}])

    def test_wrong_greeting_reports_exact_object(self):
        for message in ({"return": {}}, {"error": {"desc": "not ready"}}, {"QMP": {}}, {"QMP": True}):
            with self.subTest(message=message), self.assertRaisesRegex(RuntimeError, "greeting"):
                QMPClient(Transcript(message))

    def test_error_is_not_success(self):
        client = QMPClient(Transcript(GREETING, {"error": {"desc": "invalid command"}, "id": 1}))
        with self.assertRaisesRegex(RuntimeError, "invalid command"):
            client.command("screendump")

    def test_wrong_ids_and_unrecognized_reply(self):
        for reply in ({"return": {}, "id": 2}, {"return": {}}, {"id": 1}, {"QMP": {}},
                      {"event": "RESET", "return": {}, "id": 0},
                      {"event": "RESET", "return": {}, "id": 1},
                      {"error": {}, "return": {}, "id": 1}):
            with self.subTest(reply=reply), self.assertRaisesRegex(RuntimeError, "query-status"):
                QMPClient(Transcript(GREETING, reply)).command("query-status")

    def test_bounded_events(self):
        with self.assertRaisesRegex(RuntimeError, "too many"):
            QMPClient(Transcript(*([EVENT] * (QMPClient.MAX_EVENTS + 1)), GREETING))

    def test_invalid_frames(self):
        for frame in (b"{\n", b"[]\n", b'{"QMP":{}}', b"x"*(QMPClient.MAX_FRAME+1), b""):
            with self.subTest(length=len(frame)), self.assertRaisesRegex(RuntimeError, "QMP greeting"):
                QMPClient(Transcript(frame))

    def test_command_eof(self):
        with self.assertRaisesRegex(RuntimeError, "quit: unexpected EOF"):
            QMPClient(Transcript(GREETING, EVENT)).command("quit")


if __name__ == "__main__":
    unittest.main()
