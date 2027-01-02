"""Small, strict QMP transport for native guest acceptance tests.

Asynchronous events are not command responses. Require a real greeting and
a matching command ID; preserve unexpected server messages in diagnostics.
The underlying Unix socket has a read timeout. Bound the event count as well.
"""
import json


class QMPClient:
    MAX_EVENTS = 64
    MAX_FRAME = 1024 * 1024

    def __init__(self, wire):
        self.wire = wire
        self.sequence = 0
        greeting = self._next("greeting")
        if not isinstance(greeting.get("QMP"), dict):
            raise RuntimeError(f"QMP missing greeting: {greeting!r}")
        details = greeting["QMP"]
        if not isinstance(details.get("version"), dict) or not isinstance(details.get("capabilities"), list):
            raise RuntimeError(f"QMP malformed greeting: {greeting!r}")

    def _next(self, phase):
        for _ in range(self.MAX_EVENTS + 1):
            try:
                frame = self.wire.readline(self.MAX_FRAME + 1)
            except OSError as exc:
                raise RuntimeError(f"QMP {phase}: read failed: {exc}") from exc
            if not frame:
                raise RuntimeError(f"QMP {phase}: unexpected EOF")
            if len(frame) > self.MAX_FRAME or not frame.endswith(b"\n"):
                raise RuntimeError(f"QMP {phase}: oversized or incomplete message: {frame[:160]!r}")
            try:
                data = json.loads(frame)
            except (ValueError, UnicodeError) as exc:
                raise RuntimeError(f"QMP {phase}: invalid JSON: {frame[:160]!r}") from exc
            if not isinstance(data, dict):
                raise RuntimeError(f"QMP {phase}: expected object, got {data!r}")
            if isinstance(data.get("event"), str) and not any(k in data for k in ("QMP", "return", "error", "id")):
                continue
            return data
        raise RuntimeError(f"QMP {phase}: too many unrelated asynchronous events")

    def command(self, name, args=None):
        self.sequence += 1
        request = {"execute": name, "id": self.sequence}
        if args is not None:
            request["arguments"] = args
        self.wire.write(json.dumps(request).encode() + b"\n")
        self.wire.flush()
        response = self._next(name)
        if response.get("id") != self.sequence:
            raise RuntimeError(f"QMP {name}: response ID mismatch: {response!r}")
        if "event" in response or "QMP" in response or ("error" in response and "return" in response):
            raise RuntimeError(f"QMP {name}: ambiguous result: {response!r}")
        if "error" in response:
            raise RuntimeError(f"QMP {name}: {response['error']!r}")
        if "return" not in response:
            raise RuntimeError(f"QMP {name}: missing result: {response!r}")
        return response["return"]
