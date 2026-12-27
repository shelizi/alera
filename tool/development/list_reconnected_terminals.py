"""Prints the session id of every running terminal a Host knows.

Usage: python tool/development/list_reconnected_terminals.py CONTROL_FILE

CONTROL_FILE is the --control-file of the running Host: its name depends on what
started the Host.

Read-only. A terminal that is running but not printed has not been reconnected.
"""
import json
from pathlib import Path
import socket
import sys


def main():
    control = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    with socket.create_connection(("127.0.0.1", control["port"]), timeout=10) as connection:
        stream = connection.makefile("rwb")

        def request(number, method, payload):
            line = json.dumps({"id": number, "type": method, "payload": payload})
            stream.write(line.encode() + b"\n")
            stream.flush()
            for reply in map(json.loads, stream):
                if reply.get("id") == number:
                    if not reply.get("ok"):
                        raise SystemExit(f"{method} failed: {reply.get('error')}")
                    return reply["payload"]
            raise SystemExit(f"The Host closed the connection during {method}")

        request(1, "hello", {"protocolVersion": control["protocolVersion"], "token": control["token"]})
        for item in request(2, "orchestration.terminals", {})["items"]:
            if item["running"]:
                print(item["handle"])


if __name__ == "__main__":
    main()
