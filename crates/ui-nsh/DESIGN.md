# Unifs desktop (ui-nsh)

Desktop-only native client. Compact pointer density. Semantic colors from the NSH theme tokens. Styled controls live in `src/ui/`.

## Motion inventory

| Change | Motion | Reduced motion |
|---|---|---|
| Button / tab hover | Color wash, `instant` (120ms), ease-out | Instant wash |
| Button press | Scale 0.97, `fast` (180ms), soft settle | No scale, color only |
| Selected workspace tab | Indicator spring on `nsh/base` Tabs; label color `fast` | Indicator jumps |
| Files / Accounts / Settings / Operations panel | Dispose inactive `when` branch; no cross-fade (scroll and drafts reset on purpose) | Same |
| File row hover | Row wash, `instant` | Instant |
| File / account menu open | Platform popup; no extra app motion | Same |
| Search results replace listing | List rows swap; no stagger (data, not a reveal) | Same |
| Loading / error banners | Appear in place, no motion (status, not ceremony) | Same |
| Live / drag | None | — |

## Targets

Desktop (Linux, macOS, Windows). Not mobile or TUI in this crate.
