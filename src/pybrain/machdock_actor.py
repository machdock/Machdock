"""Machdock helper (not part of the Mac app): runs the brain's command lines as real
mouse/keyboard input with the app's own Windows backend (freefall.act.windows).

Machdock's window is the app client: it receives `computer.commands` from the brain over
the v1 session, and passes each line here. One JSON object per line on stdin:
  {"id": 1, "line": "click 10 20", "frame": [w, h], "screen": [x, y, w, h]}
  {"id": 2, "release": true}            # let go of every held key/button
Answers one JSON object per line on stdout: {"id": 1, "ok": true, "error": null}.
Screen coordinates are physical pixels (per-monitor DPI aware, like the backend).
"""

import asyncio
import json
import sys


def main() -> int:
    from freefall.act.executor import Executor
    from freefall.act.windows import WindowsBackend
    from freefall.clock import SessionClock
    from freefall.commands import Command, parse_line
    from freefall.types import DisplayGeometry, Frame

    executor = Executor(WindowsBackend(), SessionClock(), live=True)
    loop = asyncio.new_event_loop()
    print(json.dumps({"ready": True}), flush=True)
    for raw in sys.stdin:
        raw = raw.strip()
        if not raw:
            continue
        reply = {"id": None, "ok": False, "error": None}
        try:
            req = json.loads(raw)
            reply["id"] = req.get("id")
            if req.get("release"):
                executor.release_all()
                reply["ok"] = True
            else:
                w, h = (int(v) for v in req["frame"])
                sx, sy, sw, sh = (float(v) for v in req["screen"])
                cmd = parse_line(str(req["line"]), width=w, height=h)
                if not isinstance(cmd, Command):
                    reply["error"] = "bad_command: " + str(getattr(cmd, "reason", "unreadable line"))
                else:
                    frame = Frame(b"", w, h, 0.0, display=DisplayGeometry(0, sx, sy, sw, sh, 1.0))
                    res = loop.run_until_complete(executor.execute(cmd, frame))
                    reply["ok"] = res.error is None
                    reply["error"] = res.error
        except Exception as exc:  # report, never crash: the window waits for an answer
            reply["error"] = f"{type(exc).__name__}: {exc}"[:300]
        print(json.dumps(reply), flush=True)
    executor.release_all()
    return 0


if __name__ == "__main__":
    sys.exit(main())
