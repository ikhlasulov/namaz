#!/usr/bin/env python3
"""Keep the static site files carrying the same data.

`packaging/pages` keeps two views of the discussion: the nested
`comments.json` used by the page and the flat `discussion.json` for machine
readers.  The "?" popups read `assets/author-commentary.json`, and the same
text is copied into `discussion.json` as the `analysis` field.  All three
copies are committed by hand, so this script fails when they drift apart.

After editing `packaging/pages/assets/author-commentary.json` run

    ./scripts/check-pages-data.py --write

to copy the new analysis text into `discussion.json`, then commit both files.
"""

import argparse
import html
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PAGES = ROOT / "packaging" / "pages"

BRANCH_RE = re.compile(r"^\s*(?:Ветка\s+\d+\.|Прочие голоса)(?:\s|<|$)")


def load(name):
    return json.loads((PAGES / name).read_text(encoding="utf-8"))


def save(name, data):
    text = json.dumps(data, ensure_ascii=False, indent=2) + "\n"
    (PAGES / name).write_text(text, encoding="utf-8")


def walk(nodes):
    for comment in nodes:
        yield comment
        yield from walk(comment.get("replies", []))


def clean_body(value):
    lines = str(value or "").split("\n")
    while lines and BRANCH_RE.match(lines[-1]):
        lines.pop()
    return "\n".join(lines).strip()


def plain(fragment):
    text = re.sub(r"<[^>]+>", "", fragment)
    return re.sub(r"\s+", " ", html.unescape(text)).strip()


def analysis_of(node):
    return [
        plain(clean_body(section.get("body")))
        for section in node.get("sections", [])
        if clean_body(section.get("body"))
    ]


def write_analysis(discussion, commentary):
    """Copy the analysis text from author-commentary.json into discussion.json."""
    expected = {
        cid: analysis_of(node) for cid, node in commentary["nodes"].items()
    }
    changed = 0
    for comment in discussion["comments"]:
        want = expected.get(comment["id"]) or None
        if want:
            if comment.get("analysis") != want:
                changed += 1
            if "analysis" in comment:
                comment["analysis"] = want
            else:
                ordered = {}
                for key, value in comment.items():
                    ordered[key] = value
                    if key == "content":
                        ordered["analysis"] = want
                comment.clear()
                comment.update(ordered)
        elif "analysis" in comment:
            del comment["analysis"]
            changed += 1

    return changed


def fail(message):
    print(f"error: {message}", file=sys.stderr)
    raise SystemExit(1)


def check(comments, discussion, commentary):
    nested = {c["id"]: (c["score"]["value"], c["score"]["label"])
              for c in walk(comments["comments"])}
    flat = {c["id"]: c for c in discussion["comments"]}

    if set(nested) != set(flat):
        only_nested = sorted(set(nested) - set(flat))
        only_flat = sorted(set(flat) - set(nested))
        fail(f"comment ids differ: only in comments.json {only_nested}, "
             f"only in discussion.json {only_flat}")

    for cid, score in nested.items():
        got = (flat[cid]["score"], flat[cid]["score_label"])
        if got != score:
            fail(f"score of {cid} differs: comments.json {score}, "
                 f"discussion.json {got}")

    nodes = commentary["nodes"]
    if set(nodes) - set(flat):
        fail(f"analysis for unknown comments: {sorted(set(nodes) - set(flat))}")

    for cid, comment in flat.items():
        node = nodes.get(cid)
        if node is None:
            if "analysis" in comment:
                fail(f"{cid} has analysis but no node in author-commentary.json")
            continue
        if "analysis" not in comment:
            fail(f"{cid} has a node in author-commentary.json but no analysis "
                 f"in discussion.json")
        expected = analysis_of(node)
        if comment["analysis"] != expected:
            fail(f"analysis of {cid} differs from author-commentary.json")

    analyzed = sum(1 for c in flat.values() if "analysis" in c)
    print(f"ok: {len(nested)} comments, {analyzed} with analysis, "
          f"{len(nested) - analyzed} without")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--write",
        action="store_true",
        help="copy the analysis text from author-commentary.json into "
             "discussion.json before checking",
    )
    args = parser.parse_args()

    comments = load("comments.json")
    discussion = load("discussion.json")
    commentary = load("assets/author-commentary.json")

    if args.write:
        changed = write_analysis(discussion, commentary)
        if changed:
            save("discussion.json", discussion)
            analyzed = sum(1 for c in discussion["comments"] if "analysis" in c)
            print(f"updated discussion.json: {changed} comments, "
                  f"{analyzed} with analysis")
        else:
            print("discussion.json already matches author-commentary.json")

    check(comments, discussion, commentary)


if __name__ == "__main__":
    main()
