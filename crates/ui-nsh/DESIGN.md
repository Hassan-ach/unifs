# Unifs desktop (ui-nsh)

Desktop-only native client. Compact pointer density. Semantic colors come from `src/ui/theme.json` through `src/ui/theme.rs`. Styled controls live in `src/ui/`.

```mermaid
flowchart LR
    JSON["src/ui/theme.json"] --> TOKENS["theme.rs: compiled_tokens"]
    TOKENS --> ROOT["Rust root tokens at startup"]
    ROOT --> CONTROLS["src/ui/ controls"]
    CONTROLS --> SCREENS["Files / Accounts / Settings / Operations"]
    MOTION["motion.rs: instant 120ms, fast 180ms"] --> CONTROLS
```

## Motion inventory

| Change | Motion | Reduced motion |
|---|---|---|
| Button / tab hover | Color wash, `instant` (120ms), ease-out | Instant wash |
| Button press | Scale 0.97, `fast` (180ms), soft settle | No scale, color only |
| Selected workspace tab | Indicator spring on `nsh/base` Tabs; label color `fast` | Indicator jumps |
| Files / Accounts / Settings / Operations panel | Dispose inactive `when` branch; no cross-fade (scroll and drafts reset on purpose) | Same |
| File row hover | Row wash, `instant` | Instant |
| File / account menu open | Platform popup from the three-dot control; no extra app motion | Same |
| Search results replace listing | List rows swap; no stagger (data, not a reveal) | Same |
| Live search query | Results replace in place after a short idle; no button | Same |
| Encryption default selection | Segment pressed fill, `instant` | Instant fill |
| New folder / rename dialog | Fade overlay (`fast`); card sits still | Instant appear |
| Delete confirmation dialog | Fade overlay (`fast`); card sits still | Instant appear |
| Recovery keys dialog | Fade overlay (`fast`); keys listed, no stagger | Instant appear |
| Loading / error banners | Appear in place, no motion (status, not ceremony) | Same |
| Live / drag | None | — |

## Targets

Desktop (Linux and macOS). Not Windows, mobile, or TUI in this crate.
