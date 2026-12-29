# 0090: The app icon

- **Date:** 2026-11-19
- **Status:** Decided by Aaron, who chose this design from several Claude drew.
- **Spec sections:** 9.6

## Question

The Mac app still had Phase 0's placeholder icon: two teal bars on navy. Aaron asked for a C in the style of Hotline Communications' "H", the icon of the 1990s app that inspired Coldline's name.

## Decision

- **The icon is a block C with radio waves.**
  - The C is a tall, condensed block letter in deep red, shading darker towards the bottom, with fine diagonal lines like a printed texture.
  - Its outer corners are chamfered, and the ends of its arms are cut at a slant.
  - It is tilted 30° to the left, so its opening faces up and to the right.
  - Three waves come from the opening, in the same red, each wider than the last.
  - The C and the waves have a black extruded edge, going down and to the right, and a soft shadow.
  - It sits on a warm off-white rounded square, on Apple's icon grid: an 824-point square with 185-point corners, on a 1024-point canvas.
- **It nods to Hotline's mark without copying it.** It takes the feel (the block letter in red, cut ends, a black extrusion), not the drawing.
- **At 32 pixels and below, a simpler drawing is used,** with two thicker waves, since three run together at that size.
- **The app bar shows the mark, not the wordmark** (Aaron, 2026-11-19).
- **A script draws it.** `apps/client/src-tauri/icons/source/draw.py` writes `icon.svg` and `icon-small.svg`. `scripts/make-icons.sh` renders every PNG Tauri takes, and `icon.icns` with a drawing for each size.

## Why

- **Drawn by a script,** the icon can be changed by changing its numbers: the tilt, the waves and the colours. Every size is then made again the same way.
- **A drawing per size** is how macOS icon sets keep small icons crisp, rather than shrinking the large one.
- **Other designs were tried:** the C upright, square and rounded, without waves. Aaron chose this one.

## Consequences

- The app, its Dock icon and its disk image use the icon from the next Nightly.
- **The app bar shows the mark in place of the wordmark,** at Aaron's request. It is the small drawing's C and two waves, without the background square, with its dark edge offset down and to the right. The word "coldline" is gone from the bar; the window's title still names the app.
  - Its red and its edge are two shared tokens, `mark` and `markEdge`, the same in every theme as the icon is. Components read colours only from tokens.
  - It is decorative, hidden from assistive technology, as the wordmark's lines were.
- The spikes' Xcode projects keep their own icons, since they are throwaway (spikes/README.md).
