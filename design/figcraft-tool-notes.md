# FigCraft MCP surface used

The `figcraft` MCP server is available in headless mode. Tool descriptions and the local clone's `docs/mcp.md`, `docs/components-parity.md`, and `docs/auto-layout-parity.md` were read before building. The clone at `../unifs-design/figcraft` was treated as read-only.

| Tool | Use in this task |
| --- | --- |
| `list_commands` | Discover exact command IDs and parameter contracts; no guessed APIs. |
| `run_command` | Create pages, variables, components and instances; run verified engine commands. |
| `batch` | Build a screen or component tree atomically with step references. |
| `create_node` | Create frames, text, vectors and component roots with verified properties. |
| `set_properties` | Apply token-bound paints, typography, layout, sizing and handoff metadata. |
| `variable.bind` / `variable.export` | Bind semantic color, radius and font roles; export the Terrazzo token sheet. |
| `inspect_document` / `get_node` | Verify tree structure, geometry, fills, layout and component links. |
| `select` | Set explicit targets for commands. |
| `screenshot` | Render and visually inspect every frame after it is built. |
| `save_file` | Save `design/unifs-desktop.figcraft`. |
| `export` | Write each frame as a PNG under `design/exports/`. |
| `undo` / `redo` | Correct only failed or misplaced edits. |
| `open_file` | Reopen the saved native file for final verification. |
| `inspect_ui` | Confirm backend and document status. |
| `wait_for_changes` | Available for attached-app comments; headless returns immediately. |
| `pointer` / `key` / `type_text` | Available but not required for deterministic construction. |

Coordinates are page units with y down. New-node x/y are relative to the parent frame. Auto-layout children are positioned by layout, so `layout`, `gap`, `padding`, alignment and sizing are used instead of manual offsets. Repeated UI is built as main components and placed with `instance.create`; text and boolean properties are used for per-instance content and state. The Terrazzo pass preserved the original package under `vault-ledger/` before editing the active document.
