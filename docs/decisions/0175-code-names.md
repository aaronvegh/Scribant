# 0175: The code keeps its names when the product's name changes

- **Date:** 2026-12-13
- **Status:** Decided by Aaron. Replaced by [0196](0196-one-name-everywhere.md): the product has its name, and the code has it too.
- **Spec sections:** 1
- **Changes:** [0161](0161-an-earlier-name.md), [0164](0164-renaming-the-code.md)

## Decision

The name chosen on 2026-12-04 turned out not to be viable, and no other was chosen yet. Until one was, the code kept the names it had, and only what a person read was to change. The product's name was written in one place in each app and on the website, so that the change was small when it came.

## What still holds

- **The product's name is written in one place** where a person reads it: `Shared/Product.swift` in the native apps, and `website/site.json` on the website.
- **Stored and signed identifiers never change** (0161, 0164).
