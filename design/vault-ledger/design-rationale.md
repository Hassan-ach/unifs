# Unifs desktop design rationale

## Direction: the vault ledger

Unifs is designed as a working instrument, not a cloud-storage dashboard. The file list is the primary object; accounts, transfers, recovery and settings remain secondary destinations in a persistent sidebar. A thin title bar and status bar keep vault state, sync state and account health visible without turning security into a warning banner. The central idea is a **vault ledger**: every file, operation and recovery copy has a readable state and a next action.

The default theme is light, cool and mineral: a green-tinted graphite ink, quiet grey-green surfaces and one deep evergreen accent. Green means complete or selected, amber means attention, red means a consequential failure. Security is always written in words and paired with an icon, never color alone. A derived dark theme uses the same semantic roles rather than an inverted palette.

Typography follows gpui-kit's platform-UI-font rule. DejaVu Sans is the FigCraft rendering stand-in on this Linux host; implementation should use the platform/theme font. Body copy is 14 px, labels 12 px, section titles 20 px and window titles 28 px, with tabular numerals for sizes and progress. Spacing follows the kit's 2/4/8/12/16/24/32/40 scale. Controls use kit sizes and radii; files and accounts use compact rows, while onboarding and irreversible decisions use comfortable forms and dialogs.

Everyday work stays dense: stable file columns, visible encryption and integrity state, keyboard-reachable commands, resizable regions and no hover-only actions. The density pass uses 40 px file rows, 8–12 px internal gaps and 24 px section seams; 32 px is reserved for major boundaries. Empty, loading, offline, partial-failure and error states use the same layout spines as the happy path. Delete, account removal, key rotation and recovery-key regeneration name the object and consequence in an AlertDialog; routine actions do not gain confirmation friction.

## Hallmark translation

This is a native desktop product, so web-only hero, fold, section-count and CSS-stamp rules do not apply. The platform UI font required by gpui-kit takes precedence over Hallmark's display-face reflex. The OS-style title bar is real product chrome, not a decorative browser frame. Status is never a decorative dot. Sample names, sizes and emails are realistic design fixtures, not product claims or metrics. The transferable Hallmark standards are applied directly: exact alignment, restrained color, one clear focal point per screen, no template cards, no decoration without a job, and screenshot review after every frame.

**Pre-emit critique:** P5 H5 E4 S5 R5 V5. Weakest: execution across many honest states; mitigated with shared component instances, token-bound color and per-frame screenshot checks.

**Finish review:** fresh-context subagent reviewed all exports, raised 18 initial findings, and confirmed the final fix pass with no remaining concrete defects. A later density/overlap pass tightened vertical rhythm and removed all detected text, control and frame-bound collisions.
