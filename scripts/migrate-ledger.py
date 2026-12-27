#!/usr/bin/env python3
"""Write what a ledger of the first release holds as a new ledger file.

    python3 scripts/migrate-ledger.py <old ledger directory> <new ledger file>

Carried over: each call, as the events and as the session records told of it, and
the last label of each session, as a tag of the session.

Not carried over: the commits, the corrections, the records set apart as
differing and the inputs that could not be read. Run `tokenprobe import` on the
session records afterwards: it adds what ties subagents and tool calls to their
prompts, which the old ledger does not hold.

The old ledger is only read. The new file must not be there yet.
"""

import json
import re
import sys
import uuid
from pathlib import Path

FORM = 1
ENTRIES_A_LINE = 1000
AGENT_NAME = "claude_code.agent_name"
PURPOSE = "claude_code.query_source"
# What the events say of the type of every subagent they do not name.
NO_NAME = "custom"
NOT_IN_A_TAG = re.compile(r"[\s#,\x00-\x1f\x7f-\x9f]")
MOST_BYTES = 256


def documents(below):
    for path in sorted(below.rglob("*.json")):
        if path.name.startswith("._"):
            continue
        document = json.loads(path.read_text(encoding="utf-8"))
        if document["v"] != 1:
            raise ValueError(f"{path} is of a version this script does not know")
        yield document


def present(measured):
    return measured.get("present")


def text(fact, name):
    return fact["attributes"].get(name, {}).get("text") or None


def call(fact):
    key, run, tokens = fact["key"], fact["run"], fact["tokens"]
    made = {
        "path": "event" if key["path"] == "event" else "record",
        "id": key["request_id"],
        "session": fact["session_id"],
        "prompt": present(fact["prompt_id"]),
        "model": fact["model"],
        "purpose": text(fact, PURPOSE),
        "at_unix_nanos": present(fact["occurred_at"]),
        "input": tokens["input"],
        "output": tokens["output"],
        "cache_read": tokens["cache_read"],
        "cache_write": tokens["cache_write"],
    }
    if run["kind"] == "agent":
        name = text(fact, AGENT_NAME)
        made["agent"] = {"id": run["id"]}
        if name and name != NO_NAME:
            made["agent"]["name"] = name
    split = present(fact["cache_write_split"])
    if split:
        made["cache_write_split"] = [split["five_minutes"], split["one_hour"]]
    cost = present(fact["reported_cost"])
    if cost:
        made["reported_cost"] = cost["amount"]
    return {"call": {name: value for name, value in made.items() if value is not None}}


def label(document):
    said = document["label"]
    word = said["text"]
    kind, colon, rest = word.partition(":")
    if NOT_IN_A_TAG.search(word) or not kind or (colon and not rest):
        return None
    if len(word.encode()) > MOST_BYTES:
        return None
    return {
        "label": {
            "id": str(uuid.uuid4()),
            "subject": {"session": said["session_id"]},
            "says": {"tag": word},
            "by": "migration",
            "at_unix_nanos": document["made_at"],
            "strength": "estimate",
        }
    }


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    old, new = Path(sys.argv[1]), Path(sys.argv[2])
    if not (old / "ledger.json").is_file():
        sys.exit(f"{old} is no ledger of the first release: it has no ledger.json")

    facts = sorted(documents(old / "facts"), key=lambda document: document["received_at"])
    calls = [call(document["fact"]) for document in facts]
    last = {}
    for document in sorted(documents(old / "labels"), key=lambda document: document["made_at"]):
        last[document["label"]["session_id"]] = document
    made = [label(document) for document in last.values()]
    labels = [entry for entry in made if entry]

    entries = calls + labels
    with new.open("x", encoding="utf-8") as ledger:
        for start in range(0, len(entries), ENTRIES_A_LINE):
            line = {"v": FORM, "entries": entries[start : start + ENTRIES_A_LINE]}
            ledger.write(json.dumps(line, ensure_ascii=False) + "\n")
    print(f"records of calls: {len(calls)}")
    print(f"labels of sessions: {len(labels)}")
    print(f"labels that are no tag, left out: {len(made) - len(labels)}")


if __name__ == "__main__":
    main()
