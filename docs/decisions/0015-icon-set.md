# 0015: The icon set is Lucide

- **Date:** 2026-11-13
- **Status:** Accepted (Aaron, 2026-11-13).
- **Spec sections:** 9.2

## Question

Spec 9.2 asks for "an open icon set chosen to sit well beside Apple's". SF Symbols is ruled out, because its licence limits it to Apple platforms and the same icons must work on Windows, Linux and Android later. Which set?

## Decision

**Lucide**, under the ISC licence, which is on the allowed list.

Four sets were compared, each drawn with the same 18 icons in Coldline's themes:

| Set | Licence | Icons (Nov 2026) | Latest release | Notes |
| --- | --- | --- | --- | --- |
| **Lucide** | ISC | 2,356 | 1.72.0, 11 Nov 2026 | Neutral and geometric; stroke width adjustable; the most widely used |
| Phosphor | MIT | 1,512 in 6 weights | 2.1.1, Mar 2024 | Closest to SF Symbols, but releases have slowed sharply since 2024 |
| Tabler | MIT | 5,233 | 3.51.0, 8 Nov 2026 | Largest; busier at small sizes |
| Iconoir | MIT | 1,383 in 2 styles | 7.12.2, 4 Nov 2026 | Lightest stroke; some unusual metaphors |

These were ruled out:
- Remix Icon, because its own licence is not on the allowed list.
- Material Symbols, because it looks like Android.
- Fluent, because it looks like Windows.
- Heroicons and Radix Icons, because they have too few icons.

Lucide was chosen for four reasons:
- It is actively maintained.
- It is large enough that Coldline should seldom need to draw its own icons.
- Its stroke width can be tuned to match the weight of SF Symbols beside system controls.
- Its licence needs no exception.

## Consequences

- The Lucide dependency is added when the component library work starts (spec 6.1: add a dependency when its phase begins). That work also settles three details:
  - which package to use;
  - the stroke width at each size;
  - how icons take their colour, which must come from `@coldline/tokens` (`currentColor` set from a token).
- Coldline draws an icon only when Lucide has none. Coldline's icons follow Lucide's grid: 24 px, with 2 px padding and round joins.
- Plugin views use Coldline's components (spec 7.5), so they get the same icons.
