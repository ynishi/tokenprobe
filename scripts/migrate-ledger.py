#!/usr/bin/env python3
"""Write what a ledger of the first release holds as a new ledger file.

    python3 scripts/migrate-ledger.py <old ledger directory> <new ledger file>

Carried over: each call, as the events and as the session records told of it, and
the last label of each session, as a tag of the session.

Not carried over: the marks and sightings of the hook (the commits), the
corrections, the records set apart as differing, the inputs that could not be
read, and the labels of a session that a later one replaced. A value the new
ledger cannot hold is left out, and so is a record or a label that cannot be
kept without it. How many of each is said. Run `tokenprobe import` on the
session records afterwards: it adds what ties subagents and tool calls to their
prompts, which the old ledger does not hold.

The old ledger is only read. The new file must not be there yet. Nothing is
written when the old ledger has no directory of facts, or when the labels of a
session are not one chain.
"""

import hashlib
import json
import os
import re
import sys
import uuid
from collections import Counter
from pathlib import Path

FORM = 1
ENTRIES_A_LINE = 1000
AGENT_NAME = "claude_code.agent_name"
PURPOSE = "claude_code.query_source"
# What the events say of the type of every subagent they do not name.
NO_NAME = "custom"
CONTROL = re.compile(r"[\x00-\x1f\x7f-\x9f]")
NOT_IN_A_TAG = re.compile(r"[\s#,\x00-\x1f\x7f-\x9f]")
MOST_BYTES = 256
# The directories of the first release whose documents have no place in the new ledger.
LEFT_BEHIND = (
    ("marks", "marks of the hook"),
    ("sightings", "sightings of the hook, which tie commits to tool calls"),
    ("corrections", "corrections of commits"),
    ("differing", "records set apart as differing"),
    ("unreadable", "inputs that could not be read"),
)


def files(below):
    return (path for path in sorted(below.rglob("*.json")) if not path.name.startswith("._"))


def documents(below):
    for path in files(below):
        document = json.loads(path.read_text(encoding="utf-8"))
        if document["v"] != 1:
            raise ValueError(f"{path} is of a version this script does not know")
        yield document


def present(measured):
    return measured.get("present")


def text(fact, name):
    return fact["attributes"].get(name, {}).get("text")


def is_word(value):
    """Whether the new ledger takes the value as an id or a name."""
    return (
        bool(value.strip())
        and len(value.encode()) <= MOST_BYTES
        and not CONTROL.search(value)
    )


def usable(value, what, left_out):
    """The value, or none and one more left out when the new ledger cannot hold it."""
    if value is None or is_word(value):
        return value
    left_out[what] += 1
    return None


def call(fact, left_out):
    """The entry of a fact, or none when a value it cannot do without is no word."""
    key, run, tokens = fact["key"], fact["run"], fact["tokens"]
    required = [("request id", key["request_id"]), ("session id", fact["session_id"])]
    if run["kind"] == "agent":
        required.append(("subagent id", run["id"]))
    for what, value in required:
        if not is_word(value):
            left_out[f"records of calls left out, for their {what}"] += 1
            return None
    cost = present(fact["reported_cost"])
    made = {
        "path": "event" if key["path"] == "event" else "record",
        "id": key["request_id"],
        "session": fact["session_id"],
        "prompt": usable(present(fact["prompt_id"]), "prompt ids left out", left_out),
        "model": usable(fact["model"], "models left out", left_out),
        "purpose": usable(text(fact, PURPOSE), "purposes left out", left_out),
        "at_unix_nanos": present(fact["occurred_at"]),
        "input": tokens["input"],
        "output": tokens["output"],
        "cache_read": tokens["cache_read"],
        "cache_write": tokens["cache_write"],
    }
    if run["kind"] == "agent":
        made["agent"] = {"id": run["id"]}
        name = text(fact, AGENT_NAME)
        if name != NO_NAME:
            name = usable(name, "subagent names left out", left_out)
            if name is not None:
                made["agent"]["name"] = name
    split = present(fact["cache_write_split"])
    if split:
        made["cache_write_split"] = [split["five_minutes"], split["one_hour"]]
    if cost:
        made["reported_cost"] = usable(cost["amount"], "reported costs left out", left_out)
    return {"call": {name: value for name, value in made.items() if value is not None}}


def last_labels(below):
    """The end of the chain of labels of each session, and how many are before these ends.

    A label of the first release names the one it follows, by the digest of its
    session and of the one before that. The time it was made at does not order them.
    """
    sessions = {}
    for document in documents(below):
        said = document["label"]
        follows = said["follows"]
        before = "first" if follows == "first" else follows["after"]
        chain = sessions.setdefault(said["session_id"], {})
        if before in chain:
            sys.exit(
                f"two labels of the session {said['session_id']!r} follow the same one; "
                f"move all of them but one out of {below}. Nothing was written."
            )
        chain[before] = document
    ends, replaced = [], 0
    for session, chain in sorted(sessions.items()):
        key, reached, end = "first", 0, None
        while key in chain:
            end, reached = chain[key], reached + 1
            key = hashlib.sha256(f"label\n{session}\n{key}".encode()).hexdigest()
        if reached != len(chain):
            sys.exit(
                f"labels of the session {session!r} follow one that is not in {below}; "
                "restore it, or move them out. Nothing was written."
            )
        ends.append(end)
        replaced += reached - 1
    return ends, replaced


def label(document, left_out):
    said = document["label"]
    session = said["session_id"]
    if not is_word(session):
        left_out["labels left out, for their session id"] += 1
        return None
    word = said["text"].removeprefix("#")
    kind, colon, rest = word.partition(":")
    if (
        NOT_IN_A_TAG.search(word)
        or not kind
        or (colon and not rest)
        or len(word.encode()) > MOST_BYTES
    ):
        left_out["labels left out, for they are no tag"] += 1
        return None
    return {
        "label": {
            "id": str(uuid.uuid4()),
            "subject": {"session": session},
            "says": {"tag": word},
            "by": "migration",
            "at_unix_nanos": document["made_at"],
            "strength": "estimate",
        }
    }


def create(new):
    """The new file, for this user alone, as are the directories made for it."""
    for directory in reversed([above for above in new.parents if not above.exists()]):
        directory.mkdir(mode=0o700, exist_ok=True)
    descriptor = os.open(new, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    return open(descriptor, "w", encoding="utf-8")


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    old, new = Path(sys.argv[1]), Path(sys.argv[2])
    if not (old / "ledger.json").is_file():
        sys.exit(f"{old} is no ledger of the first release: it has no ledger.json")
    if not (old / "facts" / "v1").is_dir():
        sys.exit(f"{old} has no facts/v1 to read the calls from. Nothing was written.")

    left_out = Counter()
    facts = sorted(documents(old / "facts"), key=lambda document: document["received_at"])
    made = [call(document["fact"], left_out) for document in facts]
    calls = [entry for entry in made if entry]
    ends, replaced = last_labels(old / "labels")
    made = [label(document, left_out) for document in ends]
    labels = [entry for entry in made if entry]

    entries = calls + labels
    with create(new) as ledger:
        for start in range(0, len(entries), ENTRIES_A_LINE):
            line = {"v": FORM, "entries": entries[start : start + ENTRIES_A_LINE]}
            ledger.write(json.dumps(line, ensure_ascii=False) + "\n")
    print(f"records of calls: {len(calls)}")
    print(f"labels of sessions: {len(labels)}")
    for what, count in sorted(left_out.items()):
        print(f"{what}: {count}")
    print(f"labels replaced by a later one, not carried over: {replaced}")
    for directory, what in LEFT_BEHIND:
        print(f"{what}, not carried over: {sum(1 for _ in files(old / directory))}")


if __name__ == "__main__":
    main()
