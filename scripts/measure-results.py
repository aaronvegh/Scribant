#!/usr/bin/env python3
"""Prints each measure in a log against its budget in spec 9.4 (decisions 0089 and 0157).

    measure-results.py LOG --version V [--mobile] [--memory FILE --started FILE] [--app PATH]

`scripts/measure-mac.sh` calls it once it has the app's log, as the iPhone's script did. The
log holds the `measured` events the app writes when started with SCRIBANT_MEASURE=1. On the Mac
the script also passes its memory readings and the app, for the desktop's own budgets; with
`--mobile`, a cold start's budget is the phone's.
"""

import argparse
import os
import re
import statistics
import subprocess

parser = argparse.ArgumentParser()
parser.add_argument("log")
parser.add_argument("--version", required=True)
parser.add_argument("--mobile", action="store_true")
parser.add_argument("--memory")
parser.add_argument("--started")
parser.add_argument("--app")
args = parser.parse_args()

ansi = re.compile(r"\x1b\[[0-9;]*m")
line = re.compile(r'measured kind="?([a-z-]+)"? millis=([0-9.e+]+) detail="?([^"]*)"?')
times, scrolls, parts = {}, [], {}
for raw in open(args.log, errors="replace"):
    m = line.search(ansi.sub("", raw))
    if not m:
        continue
    kind, millis, detail = m.group(1), float(m.group(2)), m.group(3)
    if "arrived=" in detail:
        split = dict(f.split("=") for f in detail.split() if "=" in f)
        parts.setdefault(kind, []).append((float(split["arrived"]), float(split["drawn"]), millis))
    if kind == "scroll":
        fields = dict(f.split("=") for f in detail.split() if "=" in f)
        scrolls.append((float(fields.get("fps", 0)), int(fields.get("slow", 0)), int(fields.get("frames", 0))))
    else:
        times.setdefault(kind, []).append(millis)


def p95(values):
    ordered = sorted(values)
    return ordered[min(len(ordered) - 1, round(0.95 * (len(ordered) - 1)))]


def row(name, budget, verdict, detail):
    print(f"  {name:<34} {budget:<22} {verdict:<6} {detail}")


print(f"  Scribant {args.version}\n")
row("Measure", "Budget (at p95)", "", "Measured")
start = (2000, "under 2 s") if args.mobile else (1500, "under 1.5 s")
budgets = [
    ("cold-start", "Cold start to a usable view", *start),
    ("switch-conversation", "Switching conversation", 100, "under 100 ms"),
    ("switch-mailbox", "Switching mailbox", 100, "under 100 ms"),
    ("send", "Sent message visible", 50, "under 50 ms"),
    ("search", "Search results from the server", 500, "under 500 ms"),
]
for kind, name, limit, budget in budgets:
    values = times.get(kind, [])
    if not values:
        row(name, budget, "-", "not measured: nothing was timed")
        continue
    # Each budget is judged at the 95th percentile, so one hiccup does not decide it; the worst
    # is shown beside it.
    verdict = "met" if p95(values) < limit else "missed"
    row(name, budget, verdict, f"n={len(values)} median {statistics.median(values):.0f} ms, p95 {p95(values):.0f} ms, worst {max(values):.0f} ms")
    # Where a switch's or a send's time went, at its median: until the core's result reached
    # the page, then React drawing it, then the browser painting.
    if parts.get(kind):
        arrived = statistics.median(p[0] for p in parts[kind])
        drawn = statistics.median(p[1] - p[0] for p in parts[kind])
        paint = statistics.median(p[2] - p[1] for p in parts[kind])
        row("", "", "", f"  median: {arrived:.0f} ms to arrive, {drawn:.0f} ms to draw, {paint:.0f} ms to paint")
if scrolls:
    rates = [s[0] for s in scrolls]
    slow = sum(s[1] for s in scrolls)
    frames = sum(s[2] for s in scrolls)
    # Judged like the others: at the 95th percentile from the slow end, so one hitch does not
    # decide it. 58 allows for frames timed a little either side of 60.
    slowest = sorted(rates)[min(len(rates) - 1, round(0.05 * (len(rates) - 1)))]
    verdict = "met" if slowest >= 58 else "missed"
    row("Scrolling long lists", "60 frames a second", verdict, f"n={len(scrolls)} median {statistics.median(rates):.0f} fps, lowest {min(rates):.0f} fps, {slow} of {frames} frames slow")
else:
    row("Scrolling long lists", "60 frames a second", "-", "not measured: nothing was scrolled")


def footprints(path):
    total, found = 0, []
    for entry in open(path):
        m = re.search(r"^(\S+) \[(\d+)\].*Footprint: (\d+) B", entry)
        if m:
            total += int(m.group(3))
            found.append(f"{m.group(1).split('.')[-1]} {int(m.group(3)) / 2**20:.0f}")
    return total, found


def page_categories(path):
    """Where the page's memory is: WebKit's categories, as `footprint` lists them."""
    sizes, page = {}, False
    units = {"B": 1, "KB": 2**10, "MB": 2**20, "GB": 2**30}
    for entry in open(path + ".categories", errors="replace"):
        if "Footprint:" in entry:
            page = "WebContent" in entry
            continue
        m = re.match(r"^\s*([\d.]+) (B|KB|MB|GB)\s+\S+ \S+\s+\S+ \S+\s+\d+\s+(.+?)\s*$", entry)
        if page and m and m.group(3) != "TOTAL":
            sizes[m.group(3)] = float(m.group(1)) * units[m.group(2)]
    return sizes


# Memory and the installer are the desktop's budgets alone.
if args.memory is not None:
    total, found = footprints(args.memory)
    if total:
        verdict = "met" if total < 300 * 2**20 else "missed"
        row("Memory at rest", "under 300 MB, 3 orgs", verdict, f"{total / 2**20:.0f} MB: " + ", ".join(found))
        if args.started is not None:
            before, before_found = footprints(args.started)
            if before:
                row("", "", "", f"before use: {before / 2**20:.0f} MB: " + ", ".join(before_found))
            # The page's categories that grew most between before use and at rest.
            after, earlier = page_categories(args.memory), page_categories(args.started)
            grown = sorted(after, key=lambda c: after[c] - earlier.get(c, 0), reverse=True)[:4]
            if grown:
                row("", "", "", "the page's most grown: " + ", ".join(f"{c} {earlier.get(c, 0) / 2**20:.0f} to {after[c] / 2**20:.0f}" for c in grown))
    else:
        row("Memory at rest", "under 300 MB, 3 orgs", "-", "not measured")
if args.app is not None:
    size = int(subprocess.run(["du", "-sk", args.app], capture_output=True, text=True).stdout.split()[0]) * 1024
    row("App installed", "installer under 40 MB", "met" if size < 40 * 2**20 else "missed", f"{size / 2**20:.0f} MB installed; the download is smaller")
print(f"\n  The log is in {os.path.dirname(os.path.abspath(args.log))}")
