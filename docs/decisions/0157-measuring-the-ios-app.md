# 0157: How the iOS app is measured against the performance budgets

- **Date:** 2026-12-03
- **Status:** Decided. Claude chose how to measure, which Aaron delegates. The measuring is deferred, by Aaron, until there is data enough to exercise it (below).
- **Spec sections:** 9.4
- **Plan:** phase-3-plan.md, step 15
- **Builds on:** [0089](0089-measuring-the-performance-budgets.md), [0121](0121-the-ios-app.md)

## Question

Step 15 asks for the mobile budgets of spec 9.4 to be measured on Aaron's iPhone, by a script, as the Mac's are (0089). On the Mac, `scripts/measure-mac.sh` starts the app with `COLDLINE_MEASURE=1` and reads its log. An iPhone app is not started from a terminal, and its log stays on the phone. How is the same done there?

## Decision

**The app times itself as it does on the Mac.** The page's timings and the cold start are the same code on both: the same kinds, the same start and end of each, and the same check in Rust. On iOS the cold start begins where the Mac's does, at the start of `main`, which calls the app's Rust first.

**`scripts/measure-ios.sh` runs it from the Mac, with the iPhone on its cable:**
1. It builds the app optimised, as the App Store's is, but signed for development. `scripts/ios-device.sh` gains `--release` for this. A build signed for development is one the Mac may start with settings and read the files of; TestFlight's build is not.
2. It installs that build in place of the one on the iPhone.
3. It starts the app five times with `devicectl`, which passes `COLDLINE_MEASURE=1`. Each start ends any copy already running, so each is cold. While measuring, the app on iOS writes its log to `Library/Caches/coldline-measure.log` in its own container, new at each start. The script copies it to the Mac with `devicectl` after each start, then empties it on the iPhone, so a start's log is never taken for the one before.
4. It starts the app once more for Aaron to switch, send, search and scroll as it asks, then ends it.
5. It prints each measure against its mobile budget, and keeps the log in `~/Library/Logs/Coldline/measure-ios-<time>/`.

**The budgets judged are the mobile ones:** cold start under 2 s; switching conversation or mailbox under 100 ms; a sent message under 50 ms; search under 500 ms at the 95th percentile; scrolling at 60 frames a second. Memory at rest and the installer are the desktop's alone in spec 9.4, so the script does not read them.

**Both scripts print their results with `scripts/measure-results.py`,** which was the Mac script's own table. Each budget is still judged at the 95th percentile, as 0089 decided.

**The iPhone is used folded,** so each app has one column. In two columns, what is chosen is drawn by the detail column's page (0128), so a switch begins in one page and is painted in the other, and neither can time it.

## Why

- **The same timings on both** means a result on the iPhone can be set beside the Mac's.
- **An optimised build:** a debug build's Rust is many times slower, and would measure nothing a person sees.
- **From the Mac, over the cable,** nothing is sent anywhere, as on the Mac. The log stays on the phone only until the script empties it.
- **A file, not the console.** `devicectl --console` brings back only the app's standard output, and on Aaron's Duo it brought back nothing, from standard output or standard error. A build signed for development lets the Mac read its container, which works.

## Consequences

- Aaron's iPhone runs the development build after a run, until TestFlight's is installed again. It uses the development push service until then.
- Spec 9.4 says how the mobile budgets are measured.

## Results

**First run, 2026-12-03,** by Claude, on Aaron's iPhone Duo, folded, with his org account, to check the script: the five starts and one more, with no session.

| Budget | Result |
| --- | --- |
| Cold start, under 2 s | **Met:** 279 ms median, 348 ms at p95 and worst, n=6 |

**Second run, 2026-12-03,** by Aaron, on the same iPhone, folded, with the session:

| Budget | Result |
| --- | --- |
| Cold start, under 2 s | **Met:** 259 ms median, 295 ms at p95 and worst, n=6 |
| Switching conversation, under 100 ms | **Met:** 38 ms median, 86 ms at p95, 117 ms worst, n=12. At the median, 18 ms to arrive, 13 ms to draw and 6 ms to paint |
| Switching mailbox, under 100 ms | **Met:** 28 ms median, 41 ms at p95 and worst, n=8 |
| Sent message visible, under 50 ms | **Met:** 34 ms median, 49 ms at p95 and worst, n=4. At the median, 17 ms to arrive, 5 ms to draw and 12 ms to paint |
| Search, under 500 ms | Nothing was timed |
| Scrolling, 60 frames a second | Nothing was timed |

**Third run, 2026-12-04,** by Aaron, on the same iPhone, folded, searching and scrolling, which the second run did not time:

| Budget | Result |
| --- | --- |
| Cold start, under 2 s | **Met:** 253 ms median, 273 ms at p95 and worst, n=6 |
| Switching conversation, under 100 ms | 113 ms and 125 ms, n=2. The first was the first conversation opened after the start, 74 ms of it to arrive. The second came just after a search, so it was likely opened at a result, which shows every message from there to the newest, not the newest fifty: 27 ms to arrive, 42 ms to draw and 56 ms to paint |
| Switching mailbox, under 100 ms | **Met:** 33 ms and 38 ms, n=2 |
| Search, under 500 ms | **Met:** 52 ms median, 183 ms at p95 and worst, n=3 |
| Scrolling, 60 frames a second | **Met:** 60 frames a second over 581 frames, 8 of them slow, n=1 |

**Deferred, 2026-12-04, by Aaron.** The times are good, and he cannot tell them apart in use. The org holds too little yet to exercise the budgets: too few conversations, messages and mail to make a long list or a search work hard, and too few timings for a 95th percentile to mean much. The measuring is taken up again once there is fixture data enough to exercise it, with the script as it is. A conversation opened at a search result, which shows everything from the result to the newest, is to be timed then.
