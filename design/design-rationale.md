# Unifs desktop design rationale

## Direction: Terrazzo specification ledger

Unifs is redesigned as a materials-library specification ledger for encrypted files. The product keeps its familiar desktop shell, but the visual system follows Hallmark's Terrazzo theme: off-white paper, near-black ink, rust as the only decorative signal, square surfaces, 2 px ink rules and hard-offset elevation. The file list remains the primary object; accounts, activity, security and settings are ruled registers rather than dashboard cards.

The shell is `TitleBar + Sidebar + resizable Content + StatusBar`. The sidebar is a quiet paper-2 index, the work region is plate white, and the status bar is an ink band with paper text. File work stays dense with stable columns, visible encryption and integrity state, keyboard-reachable commands and no hover-only actions. Onboarding and reconnect flows use white request cards with square fields, 2 px ink borders and a 14 px hard offset. Destructive decisions use the same card anatomy with a rust danger outline.

Typography uses three roles. **Syne Bold** is the display and section face, **Onest 400/500** carries body and labels, and **JetBrains Mono 500** carries keys, hashes and measured values. Exported previews currently use local Inter Display/Inter/Fira Code stand-ins because the static binary assets are introduced in implementation work unit W1a. The token CSS names the production targets; real-font metrics must be revalidated against the binary before visual sign-off.

Body copy is 14 px, labels 12 px, section titles 20 px and display titles 28–30 px. Spacing stays on the 2/4/8/12/16/24/32/40 scale. Every ordinary corner radius is zero; only legitimate counts and focus affordances may remain circular.

Everyday screens keep the same layout spines across full, loading, empty, failure and partial-success states. Color never carries state alone: status is written and paired with an icon. Rust marks selection, focus, warnings and the single flagged row; success, danger and info use restrained semantic colors only where the product distinguishes those states. The dark proof derives warm near-black surfaces, bone ink and lifted rust rather than inverting the light palette.

Warning foregrounds and enabled control boundaries were strengthened so normal warning text reaches at least 4.5:1 and control boundaries reach at least 3:1. Decorative hairlines remain deliberately subtle through a separate border token.

## Hallmark translation

This is a native desktop product, so web-only hero, fold, section-count and CSS-animation rules do not apply. The OS title bar is real product chrome, not a decorative browser frame. Terrazzo lends its palette, faces, radius and surfaces; it does not impose a marketing layout or navigation pattern. The transferable Hallmark standards are applied directly: token-bound color and font roles, restrained accent footprint, square controls, one clear focal point per screen, no invented metrics, no decorative status dots, no card-inside-card composition, and screenshot review after the redesign.

Reference-only frames (49–53) are specification artifacts. They must not be mistaken for shippable product screens or navigable destinations.

**Pre-emit critique:** P4 H4 E4 S4 R5 V4. Weakest: execution across 67 honest states; mitigated with shared components, global semantic tokens and per-frame geometry checks.

**Finish review:** the previous Vault Ledger package is preserved intact under `vault-ledger/`. The Terrazzo pass recomposed the cover, token sheet, shell, request cards, dialogs, tables and register seams across all 67 frames. A fresh-context export review raised 12 visual finish issues and a separate honesty audit raised 19 behavior, fixture and handoff inconsistencies. A corrected implementation review then raised contract, lifecycle, accessibility and font issues; the design and plan were reconciled with the current code and pinned gpui-kit sources. Automated geometry checks found no text-text overlaps, control overlaps or out-of-frame content in the corrected exports.
