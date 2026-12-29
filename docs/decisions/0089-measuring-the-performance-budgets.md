# 0089: How the Mac app is measured against the performance budgets

- **Date:** 2026-11-19
- **Status:** Decided. Claude chose how to measure, which Aaron delegates. Aaron ran it on Nightly 94 on 2026-11-19; the results and the plan for each budget missed are below.
- **Spec sections:** 9.4, 11

## Question

Phase 1's gate asks for the performance budgets of spec 9.4 that apply to Phase 1 to be measured on the Mac. Each must be met, or have a recorded plan. All seven apply:
- cold start;
- switching channel or mailbox;
- a sent message showing;
- scrolling long lists;
- memory at rest with three org accounts;
- the installer's size;
- search results from the server.

Nothing measured them yet. Most can only be measured in the signed app, with Aaron's accounts and the instance's data, on his Mac.

## Decision

**The app times itself, only when asked.** Started with `COLDLINE_MEASURE=1`, the app writes each timing to its log, as a `measured` event on the `coldline::measure` target. Otherwise nothing is timed. Nothing is kept or sent anywhere.

**Each timing ends when what was asked for has been painted:** the frame after it is on the page.

| Measure | Starts | Ends |
| --- | --- | --- |
| Cold start | The start of `main` | The first view the person can use is painted from the cache: Chat's list, Mail's list or Home |
| Switching conversation | A conversation is chosen in Chat's list | Its messages are painted |
| Switching mailbox | A mailbox or list is chosen in Mail | Its list is painted |
| Sent message visible | Send | The message is painted, before the server answers |
| Search | The search is sent, after the typing settles | The server's first page arrives |
| Scrolling | Any scroll | 200 ms after the last scroll event. It logs the frames a second, and how many frames took over 25 ms |

**Memory and size are measured from outside the app.**
- Memory at rest is every Coldline process's footprint added up, after a minute untouched. This includes the WebKit processes macOS starts for it ("Coldline Web Content", "Coldline Graphics and Media", "Coldline Networking"), measured with `footprint`.
- The installer's size is the release's disk image, and the installed app's size is shown beside it.

**`scripts/measure-mac.sh` runs it all on the Mac:**
1. It starts the app five times for the cold start.
2. It starts the app once more for Aaron to switch, send, search and scroll as it asks.
3. It measures memory after a minute untouched.
4. It prints each measure against its budget, and keeps the log in `~/Library/Logs/Coldline/`.

**Each budget is judged at the 95th percentile,** so one hiccup does not decide it. The worst time is shown beside it.

## Why

- **Timing in the page, not from outside,** is the only way to know when what the person asked for is on screen. The shell logs what the page reports, and refuses anything that is not a believable timing of a known kind.
- **Only when asked:** an app that timed everyone all the time would be doing work for nobody.
- **A frame after painting** is when the person can see it, not when React has finished.
- **Memory includes WebKit's processes.** They are most of the app's memory, and Activity Monitor counts them as Coldline's too.

## Consequences

- **First readings, from outside the app:**
  - The installer met its budget: Nightly 90's disk image is about 10 MB, against 40 MB, and the app is 26 MB installed.
  - Memory, read once while Aaron was using the app (not at rest), was about 800 MB against 300 MB, across seven processes:
    - two web content processes, 242 MB and 338 MB;
    - graphics, 145 MB;
    - the app itself, 51 MB;
    - AutoFill, 20 MB;
    - networking, 7 MB.

    The second web content process means a second window was open, or one closed without going away. The script's reading at rest will say more.
- **Spec 9.4** says how the budgets are measured.
- **Scrolling is timed on the page's main thread.** WebKit may scroll on another thread, so a list can look smooth while the main thread is slow. The frame rate measured is the one a long list's own work affects.

## Results

Aaron ran the script three times on Nightly 94, on 2026-11-19, with one org account, Harbor, the fixture org:
- **Run 1:** the server could not be reached, because its ports were not published. Everything but search is measured from the Mac's own copy, so those readings stand.
- **Run 2:** the server was reachable, and the full session was done, scrolling long channels to the top.
- **Run 3:** only searches, in the Search app. Choosing from ⌘K's list matches names on the Mac and never asks the server, so run 2 timed no searches.

| Budget | Result |
| --- | --- |
| Cold start, under 1.5 s | **Met:** about 630 ms median, 737 ms worst |
| Switching mailbox, under 100 ms | **Met:** 40 ms median, 53 ms at p95 |
| Search, under 500 ms | **Met:** 102 ms median, 189 ms at p95 |
| Installer, under 40 MB | **Met:** a 10 MB disk image; 27 MB installed |
| Switching conversation, under 100 ms | **Missed:** 104 ms median and 385 ms at p95 in run 1; 217 ms and 482 ms in run 2 |
| Sent message visible, under 50 ms | **Missed:** 63 to 84 ms in run 1; 37 to 84 ms in run 2 |
| Scrolling, 60 frames a second | **Met in run 1** (59 fps at p95 of 14 scrolls), **missed in run 2** (55 fps, the slowest of 9 scrolls) |
| Memory at rest, under 300 MB with three orgs | **Missed after use:** 225 MB in run 1, 323 MB after run 2's full session, 256 MB after run 3's searches; WebKit's page was 130, 234 and 168 MB. Three orgs were not tried |

**One cause behind the misses.** Chat showed every message the Mac held of a conversation:
- the core built them all on every switch and every change, and the page drew them all;
- the page also found each message by searching the list, n² comparisons for n messages;
- the Mac keeps what it reads back, so once a long channel had been scrolled to its top, every later switch to it built and drew the whole of it. That is why run 2 was slower than run 1, and why memory grew with use.

Built in a test, a 3,000-message channel took 30 ms in the core; most of the time went to sending it to the page and drawing it.

## The plan for the misses

**A window on each conversation:**
- The live query takes `newest`, how many of the newest messages to show, and `through`, a message being landed on to reach back to.
- Chat opens a conversation at its newest 100 messages. Scrolling up to the oldest shown widens the window by 100 from what the Mac holds, and only asks the server once that is all shown. The widening keeps the messages on screen while it happens.
- Switching away and back starts at 100 again.
- The core reads only those messages, through the store's `parent` index: 100 of 3,000 build in under a millisecond.
- The page finds each message by id.

**Not done, unless the next run shows they are needed:**
- **Fewer queries per message.** With a window, the core's part is under a millisecond.
- **Showing a sent message before the core does.** The core's pending view (decision 0054) is the one place a message's state is decided. A second copy in the page would have to agree with it. The core already shows a sent message within its 8 ms gather; the time went to rebuilding and drawing the whole conversation.

**Scrolling** is judged at the 95th percentile like the rest. Before, the script judged it by the slowest scroll, which made run 1 look like a miss. A smaller page should also help it.

**Next:** Aaron runs the script once more on a Nightly with the window, with every org account he uses. Any budget still missed gets its own plan.

## Second round

Aaron ran the script on Nightly 96, with the window, on 2026-11-19:
- **Memory at rest was met:** 229 MB.
- **Switching conversation still missed:** 202 ms median, 412 ms at p95.
- **A sent message was slower:** 118 ms median, 169 ms at p95.
- **Scrolling missed** on one scroll of nine, at 38 fps.

So the window was not the main cost. Claude then timed each live query on the fixture org built on a Mac, with a device enrolled as its Owner, instead of reasoning from the code.

**The cause: SQLite read every message in the org.**
- Two live queries were far slower than the rest: Chat's list of conversations took 134 ms and Home 149 ms.
- Any change runs both again, one after the other, on the account's one thread. That includes marking a conversation read, which every switch does, and a send. A conversation opened meanwhile waits for them.
- They were slow because the store's queries for a conversation's messages filter on `parent` and `type`, and the store had an index on each column alone. Without statistics, SQLite chose `objects_type`, the index added for Chat's list in schema 7. So counting a conversation's unread messages, finding its newest one, and reading its window each went through every message in the org.

**The fixes:**
- **One index on `(parent, type)`,** in place of the one on `parent` alone. It finds a conversation's messages directly, in id order. A test checks, with `EXPLAIN QUERY PLAN`, that these queries use it.
- **Replies in a window are read from the conversation's descendants** (`CROSS JOIN`, which fixes SQLite's join order), not from every message.
- **Mail's views share one reading of the store** until it changes, instead of each reading all the user's mail again. The key is the connection's count of changed rows, which every write raises.
- **A pass runs the newest watches first,** so the conversation the person just opened, or is sending in, is not queued behind the list and Home.

| Query, on the fixture org | Before | After |
| --- | --- | --- |
| Chat's list of conversations | 134 ms | 6 ms |
| Home | 149 ms | 20 ms, or 7 ms when Mail's reading is already made |
| A conversation's newest 100 | 27 ms | 5 ms |
| Mail's navigation, drafts | 13 ms each | 13 ms for the first after a change, then under 0.2 ms |

**Found, not yet addressed:**
- **The unread mentions** take about 5 ms of each conversation's window. They read all of the user's notifications.
- **Reading a long conversation back to its start** is slow, page by page: every conversation of the fixture org had not been read back after 15 minutes. It does not touch a budget, but scrolling to the top of a long channel waits on it.

## Third round

Aaron ran the script on Nightly 97, with the index, on 2026-11-19:
- **Switching conversation** fell to 94 ms median, but missed at p95: 303 ms.
- **A sent message** took 76 to 86 ms, every time.
- **Scrolling was met:** 60 to 66 fps.
- **Cold start** was 508 ms.
- **Memory at rest** was 304 MB, just over.

Simulated in the core on the fixture org, at Aaron's pace, a switch's result is ready in 9 ms (24 ms at worst), and a sent message's in 21 ms. So most of the time is on the page.

**The page drew every row again on every update.** Nothing in the list was memoised:
- Any live result re-rendered every visible message, with its rich text. That includes the conversation's own updates, and also the list's unread counts, Home and someone typing.
- Each result also arrives as new objects, so even an unchanged message looked new.

**The fix:**
- **Each message row is memoised.**
- **Its props are values or stable functions:** the conversation's id rather than its list entry, the one message to mark unread from rather than every message, and this message's held change rather than every one.
- **A message that has not changed keeps the object it had,** so its row is not drawn again.

**The timings now say where the time goes.** A switch and a send record when the core's result reached the page and when React had drawn it. The script prints the median of each part, so the next run shows whether any time remains in the core, in drawing or in painting.

**Not yet addressed:** memory at rest, 304 MB with one org, against 300 MB with three. WebKit's page was 210 MB of it.


## Fourth round

Aaron ran the script on Nightly 98, with the memoised rows, on 2026-11-20:
- **A sent message was met:** 29 ms median, 37 ms at p95. It took 18 ms to arrive, 3 ms to draw and 8 ms to paint.
- **Switching mailbox was met:** 39 ms at p95.
- **Search was met:** 70 ms at p95.
- **Memory at rest was met:** 272 MB, with one org.
- **Cold start was met:** 511 ms at p95.
- **Switching conversation** fell to 70 ms median, but missed at p95: 174 ms. A median switch took 26 ms to arrive, 22 ms to draw and 19 ms to paint. The slow switches spent most of their time drawing and painting: the slowest, 192 ms, took 87 ms to draw and 67 ms to paint.
- **Scrolling** missed at p95. Aaron's three scrolls of long lists ran at 60 fps with no slow frames. The misses were four short scrolls, each starting as a message was sent and the list moved to the newest one. Each had five slow frames.

**What a switch draws.** A Storybook page timed drawing 100 messages in WebKit. Every row built the whole actions toolbar, hidden until the row is pointed at: its tooltips, its menu, the reminder and delete dialogs, and their icons. The toolbars were about 60% of the drawing time and 70% of the painting.

**The fix:** a row builds its toolbar only once it is reached. That happens when the pointer moves over it, focus comes to it, or its menu opens by a right-click or a long press. Once built, the toolbar stays, so a dialog it opened is never taken away. In the same test, 100 messages took about 45 ms to draw rather than 120, and 32 ms to paint rather than 115. These times are in React's development build, so the app is quicker than this.

**The keyboard still reaches the actions.** The toolbar's buttons were the row's tab stops. Now the row itself takes focus, as an article in a feed does (WAI-ARIA), and its toolbar follows it. The ring and the row's highlight show only when focus came from the keyboard: a row clicked, or given focus back when a dialog closes, is not marked.

**Not yet addressed:** the slow frames after a send. The next run will show whether lighter rows remove them.

## Fifth round

Aaron ran the script on Nightly 99, with rows that draw their actions only when reached, on 2026-11-20. Every budget but memory was met:
- **Switching conversation:** 55 ms median, 92 ms at p95. A median switch took 20 ms to arrive, 17 ms to draw and 12 ms to paint.
- **Switching mailbox:** 32 ms at p95.
- **A sent message:** 30 ms median, 47 ms at p95.
- **Search:** 90 ms at p95.
- **Scrolling:** 60 fps or more in every scroll, with no slow frames, including those as messages were sent.
- **Cold start:** 562 ms at p95.

**Memory at rest missed:** 425 MB with one org, of which WebKit's page was 330 MB. Across the five runs the total was 323, 229, 304, 272 and 425 MB. Most of the difference was the page. One total cannot say what grew, or whether the page started large.

**So the script now reads memory twice:** ten seconds after the app starts, before it is used, and at rest after use. It keeps each process's categories, such as WebKit's heap and the JavaScript compiler's code, and prints the page's categories that grew most. The next run says where the memory goes before anything is changed for it.

## Sixth round

Aaron ran the script on Nightly 99 again, with the memory read before use as well, on 2026-11-20:
- **Memory at rest was met:** 205 MB, with WebKit's page 121 MB. Just after starting, before use, it was 218 MB. Use did not grow it. The page's categories that grew most were the JavaScript compiler's code, from 5 to 13 MB, and WebKit's heap, from 70 to 73 MB.
- **Why one run read 425 MB:** WebKit's heap keeps freed memory until it gives it back to the system. At rest it held 305 MB that it could give back, which `footprint` lists apart from the footprint. A reading taken before WebKit gives memory back counts it, so the total varies from run to run. The budget is judged on each run as read; the next runs show whether 425 MB happens again.
- **Switching conversation missed by a little:** 47 ms median, 104 ms at p95. Two of 20 switches were over 100 ms, at 104 and 164 ms. Both spent most of their time waiting for the conversation and drawing it. Both costs grow with the number of messages.
- **Everything else was met:** a sent message in 29 ms at p95, a mailbox in 36 ms, search in 84 ms, cold start in 660 ms, and scrolling at 60 fps or more.

**The fix:** Chat opens a conversation at its newest 50 messages rather than 100, and widens the window by 50. Fifty messages fill a tall window. If a window does show the oldest of them with room above, the list widens at once, as it does when the person scrolls up to them. Older messages the Mac holds show at once, so scrolling up is not slower.

## Closed

Aaron closed this work on 2026-11-20. The app is fast in his daily use, and further rounds would gain little. The last measured run met every budget but one: switching conversation, 104 ms at p95 against 100 ms. The halved window above is the last change made for it, and it was not measured again. The script stays, for any later check against spec 9.4.
