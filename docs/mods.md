# Inertial CSS Mods

Inertial renders its browser chrome (sidebar, toolbar, split view, glance, menus, and dialogs) and its Task Manager (`inertial://taskmanager`) as standard HTML/CSS pages. User mods are plain CSS files with no build step or scripting API.

## Location and lifecycle

- **Directory:** `%APPDATA%\Inertial\mods\`
- **Discovery & injection:** Every `.css` file in that folder is sent to the UI over the `mods` event and injected into `<head>` as `<style data-mod="<filename>.css">` in both the main chrome UI (`ui/index.html`) and the Task Manager (`ui/taskmanager.html`).
- **Toggling:** Open the **Mods** panel (sidebar footer Mods button or command palette -> *Open Mods*) to enable or disable individual `.css` files live. Disabled mods have their `<style data-mod>` node removed immediately.
- **Hot reload:** Editing or saving a `.css` file in `%APPDATA%\Inertial\mods\` updates the injected `<style data-mod>` element live without restarting Inertial.
- **Scoping:** Because mods apply to both the main chrome UI and `inertial://taskmanager`, prefer page-specific selectors (such as `#sidebar`, `.tab-item`, or `#task-table`) when targeting layout rules so changes on one view do not leak into the other.

## CSS custom properties

### Main chrome UI (`ui/style.css` and `ui/app.js`)

Defaults below are for dark mode (`:root`); light mode values apply under `:root[data-theme="light"]`.

> **Workspace-driven variables:** `app.js` writes `--accent`, `--ws-gradient`, `--grain`, and `--sidebar-width` into `<style id="ws-theme">` in `<head>`, placed right after the `style.css` `<link>` and before every injected `<style data-mod>`. Because mod stylesheets come later in `<head>`, a mod's `:root { ... }` rule overrides any of those four variables by normal source order—no `!important` needed (`!important` is optional; the starter example mods include it harmlessly). `--accent`, `--ws-gradient`, and `--grain` update when switching workspaces or editing the active workspace theme, and `--sidebar-width` updates as you drag `#sidebar-resizer`.

| Property | Default (Dark / `:root`) | Light (`:root[data-theme="light"]`) | Controls |
| --- | --- | --- | --- |
| `--accent` | `#6d8cff` *(workspace theme)* | *(workspace theme)* | Workspace accent color (active states, icons, primary buttons, split indicator). |
| `--ws-gradient` | `linear-gradient(145deg, #171b2e, #1f2544, #2a1f3d)` *(workspace theme)* | *(workspace theme)* | Full-window background behind sidebar, toolbar, and content margin. |
| `--grain` | `0.22` *(workspace theme)* | *(workspace theme)* | Opacity (`0`–`1`) of the `body::before` noise overlay. |
| `--sidebar-width` | `260px` *(JS-resized)* | same | Width of `#sidebar` (clamped between `180px` and `420px`). |
| `--dot-accent` | *(per-dot inline via JS, fallback `var(--accent)`)* | same | Fill color of each `.ws-dot` workspace switcher button (set inline per workspace from `workspace.theme.accent`). |
| `--toolbar-height` | `42px` | same | Height of `#toolbar`. |
| `--content-margin` | `8px` | same | Outer padding of `#workspace-stage` and offset of the compact sidebar overlay. |
| `--radius-sm` | `6px` | same | Small corner radius (icon buttons, URL bar, inputs, menu items). |
| `--radius` | `10px` | same | Standard corner radius (tabs, folders, essentials, toolbar, menus). |
| `--radius-lg` | `14px` | same | Large corner radius (modals, palette, glance frame, compact sidebar). |
| `--content-radius` | `12px` | same | Inner corner radius of `#content` (`.content-region`). |
| `--gap-xs` | `4px` | same | Extra-small spacing gap. |
| `--gap-sm` | `6px` | same | Small spacing gap (tab internals, toolbar controls, essentials grid). |
| `--gap` | `10px` | same | Standard spacing gap (sidebar padding, section spacing). |
| `--gap-lg` | `16px` | same | Large spacing gap. |
| `--icon-size` | `16px` | same | Width and height of `.icon` SVGs. |
| `--tab-height` | `32px` | same | Height of each `.tab-item` row. |
| `--divider-size` | `8px` | same | Hit-target thickness of `.split-divider` and `.split-grid-divider`. |
| `--dur` | `140ms` (`0ms` in battery saver / reduced motion) | same | UI transition and animation duration. |
| `--ease` | `cubic-bezier(.2, .8, .2, 1)` | same | UI transition and animation easing curve. |
| `--font-sans` | `"Segoe UI Variable", "Segoe UI", system-ui, -apple-system, sans-serif` | same | Primary UI font stack. |
| `--font-mono` | `"Cascadia Code", "Consolas", ui-monospace, monospace` | same | Monospace font stack (shortcuts, mod previews, form values). |
| `--font-size-xs` | `11px` | same | Extra-small text (section headers, badges, shortcuts, hints). |
| `--font-size-sm` | `12px` | same | Small text (folder names, URL bar text, form labels, buttons). |
| `--font-size` | `13px` | same | Base UI and tab title font size. |
| `--font-size-lg` | `15px` | same | Large text (workspace name, modal titles, palette input). |
| `--bg` | `#141722` | `#eef2f5` | Base solid theme surface color (e.g., `<select>` options, flat backgrounds). |
| `--bg-elevated` | `rgba(24, 27, 38, 0.92)` | `rgba(252, 253, 255, 0.94)` | Elevated surfaces (menus, dialogs, palette, glance header, compact sidebar). |
| `--sidebar-bg` | `rgba(16, 19, 29, 0.42)` | `rgba(255, 255, 255, 0.42)` | Translucent background of `#sidebar`. |
| `--toolbar-bg` | `rgba(16, 19, 29, 0.28)` | `rgba(255, 255, 255, 0.32)` | Translucent background of `#toolbar` and `.split-pane-bar`. |
| `--surface` | `rgba(255, 255, 255, 0.06)` | `rgba(15, 23, 42, 0.05)` | Subtle interactive fill (workspace header, essentials, URL bar, cards). |
| `--surface-hover` | `rgba(255, 255, 255, 0.11)` | `rgba(15, 23, 42, 0.09)` | Hover state fill for tabs, buttons, folders, and menu items. |
| `--surface-active` | `rgba(255, 255, 255, 0.16)` | `rgba(15, 23, 42, 0.13)` | Pressed/fallback fill (close button hover, favicon letter tiles, switches). |
| `--border` | `rgba(255, 255, 255, 0.1)` | `rgba(15, 23, 42, 0.1)` | Default hairline border. |
| `--border-strong` | `rgba(255, 255, 255, 0.18)` | `rgba(15, 23, 42, 0.2)` | Emphasized border (modals, menus, inputs, split dividers, scrollbar thumb). |
| `--content-border` | `rgba(255, 255, 255, 0.12)` | `rgba(15, 23, 42, 0.12)` | Border around `#content` (`.content-region`). |
| `--fg` | `#f3f5fa` | `#131824` | Primary text and active foreground color. |
| `--fg-soft` | `rgba(243, 245, 250, 0.88)` | `rgba(19, 24, 36, 0.88)` | Secondary foreground color (inactive tabs, folders, toolbar buttons). |
| `--muted` | `rgba(243, 245, 250, 0.72)` | `rgba(19, 24, 36, 0.72)` | Muted text and secondary icons (section headers, URLs, sleep indicators). |
| `--danger` | `#f05a68` | `#d93848` | Destructive menu action text and icon color. |
| `--backdrop` | `rgba(8, 10, 16, 0.52)` | `rgba(15, 23, 42, 0.34)` | Scrim behind modal dialogs, command palette, and glance preview. |
| `--shadow` | `0 8px 24px rgba(0, 0, 0, 0.34)` | `0 8px 24px rgba(15, 23, 42, 0.14)` | Medium elevation shadow (split unsplit pill). |
| `--shadow-lg` | `0 20px 52px rgba(0, 0, 0, 0.48)` | `0 20px 52px rgba(15, 23, 42, 0.22)` | Heavy elevation shadow (menus, dialogs, glance frame, compact sidebar). |
| `--focus-ring` | `color-mix(in srgb, var(--accent) 80%, white)` | `var(--accent)` | Keyboard `:focus-visible` outline color. |
| `--accent-soft` | `color-mix(in srgb, var(--accent) 22%, transparent)` | `color-mix(in srgb, var(--accent) 18%, transparent)` | Tinted accent background (active tab/essential, selected options, drag-over). |
| `--accent-border` | `color-mix(in srgb, var(--accent) 52%, transparent)` | `color-mix(in srgb, var(--accent) 48%, transparent)` | Tinted accent border (active tab/essential, active split pane, agent pill). |
| `--grain-svg` | Inline `data:image/svg+xml` fractalNoise pattern | same | Repeating noise texture painted on `body::before`. |

### Task Manager (`ui/taskmanager.css` and `ui/taskmanager.js`)

Defaults below are light mode (`:root`); dark values apply under `@media (prefers-color-scheme: dark)`.

| Property | Default (Light / `:root`) | Dark (`prefers-color-scheme: dark`) | Controls |
| --- | --- | --- | --- |
| `--font-sans` | `"Segoe UI Variable Text", "Segoe UI", system-ui, -apple-system, BlinkMacSystemFont, sans-serif` | same | Body font stack. |
| `--font-mono` | `"Cascadia Mono", "Consolas", ui-monospace, SFMono-Regular, monospace` | same | Monospace font for PIDs (`.mono`). |
| `--text-xs` | `11px` | same | Pills, table headers, badges, action buttons, summary labels. |
| `--text-sm` | `12px` | same | Filter input and table cell font size. |
| `--text-md` | `13px` | same | Base body and empty-state font size. |
| `--text-lg` | `17px` | same | Page title (`.title`). |
| `--text-xl` | `20px` | same | Summary card primary metric (`.summary-value`). |
| `--radius-sm` | `6px` | same | Kind badges, action buttons, clear button. |
| `--radius-md` | `10px` | same | Title mark and search box. |
| `--radius-lg` | `14px` | same | Summary cards and `.table-shell`. |
| `--radius-pill` | `999px` | same | Header pills and sleep badges. |
| `--space-1` | `4px` | same | Extra-small spacing unit. |
| `--space-2` | `8px` | same | Small spacing unit. |
| `--space-3` | `12px` | same | Medium spacing unit (grid/layout gaps, cell padding). |
| `--space-4` | `16px` | same | Large spacing unit. |
| `--space-5` | `20px` | same | Horizontal page padding. |
| `--dur` | `140ms` (`0ms` in battery saver / reduced motion) | same | Transition duration. |
| `--ease` | `cubic-bezier(.2, .8, .2, 1)` | same | Transition easing curve. |
| `--bg-canvas` | `#f3f5f9` | `#111318` | Page background (`html`, `body`). |
| `--bg-surface` | `#ffffff` | `#181b22` | Summary cards, table shell, table cells, empty state. |
| `--bg-subtle` | `#f7f8fb` | `#1d212a` | Subtle background token. |
| `--bg-header` | `#f4f6fa` | `#1c2029` | Sticky `thead th` background. |
| `--bg-footer` | `#f1f4f9` | `#1b2029` | Sticky `tfoot` totals row background. |
| `--bg-hover` | `#eef2f8` | `#222734` | Table row hover background (`tbody tr:hover td`). |
| `--bg-input` | `#ffffff` | `#14171d` | Filter input box (`.search-box`) background. |
| `--border-subtle` | `rgba(15, 23, 42, 0.08)` | `rgba(255, 255, 255, 0.075)` | Card, shell, row, and sticky-column borders. |
| `--border-strong` | `rgba(15, 23, 42, 0.14)` | `rgba(255, 255, 255, 0.14)` | Search box, header, and footer borders. |
| `--text-primary` | `#141820` | `#eef2f8` | Primary text color. |
| `--text-secondary` | `#4e586a` | `#a5b0c4` | Secondary labels, count pill, table headers. |
| `--text-muted` | `#596375` | `#94a1b8` | Placeholders, muted dashes, empty state, search icon. |
| `--accent` | `#3b76f6` | `#6ea2ff` | Default for `--focus-ring` and 60s CPU canvas sparkline stroke/fill (read by `taskmanager.js`). |
| `--focus-ring` | `var(--accent)` | `var(--accent)` | Keyboard focus outline color (`.search-box:focus-within`, `.table-wrap`, rows, buttons). |
| `--accent-soft` | `rgba(59, 118, 246, 0.12)` | `rgba(110, 162, 255, 0.15)` | Title icon badge background. |
| `--accent-ink` | `#1e56d6` | `#9cc0ff` | Title icon stroke and active sorted column header text. |
| `--shadow-card` | `0 1px 2px rgba(15, 23, 42, 0.04), 0 4px 14px rgba(15, 23, 42, 0.04)` | `0 1px 2px rgba(0, 0, 0, 0.25), 0 8px 24px rgba(0, 0, 0, 0.22)` | Summary cards and `.table-shell` elevation shadow. |
| `--live-bg` | `rgba(16, 155, 92, 0.12)` | `rgba(34, 197, 94, 0.16)` | `.sleep-live` badge background. |
| `--live-fg` | `#086b3e` | `#6ee7a0` | `.sleep-live` badge text and dot. |
| `--throttled-bg` | `rgba(217, 134, 16, 0.14)` | `rgba(245, 158, 11, 0.17)` | `.sleep-throttled` badge background. |
| `--throttled-fg` | `#8a4f00` | `#fbbf24` | `.sleep-throttled` badge text and dot. |
| `--frozen-bg` | `rgba(45, 136, 224, 0.14)` | `rgba(56, 189, 248, 0.16)` | `.sleep-frozen` badge background. |
| `--frozen-fg` | `#1862ad` | `#7dd3fc` | `.sleep-frozen` badge text and dot. |
| `--discarded-bg` | `rgba(100, 116, 139, 0.14)` | `rgba(148, 163, 184, 0.16)` | `.sleep-discarded` badge background. |
| `--discarded-fg` | `#4b5563` | `#aab6c8` | `.sleep-discarded` badge text and dot. |
| `--kind-bg` | `rgba(15, 23, 42, 0.055)` | `rgba(255, 255, 255, 0.07)` | `.kind-badge` and `.count-pill` background. |
| `--kind-fg` | `#3b4557` | `#c1cadb` | `.kind-badge` text. |
| `--danger-bg` | `rgba(220, 38, 38, 0.09)` | `rgba(248, 113, 113, 0.14)` | `.action-kill` ("End") button background. |
| `--danger-bg-hover` | `rgba(220, 38, 38, 0.16)` | `rgba(248, 113, 113, 0.24)` | `.action-kill` hover background. |
| `--danger-fg` | `#b91c1c` | `#fca5a5` | `.action-kill` text color. |
| `--warn-fg` | `#9a4706` | `#fbbf24` | `.level-warn` text (CPU or GPU engine >= 20%). |
| `--high-fg` | `#b91c1c` | `#f87171` | `.level-high` text (CPU or GPU engine >= 50%). |
| `--power-bg` | `rgba(217, 134, 16, 0.14)` | `rgba(245, 158, 11, 0.16)` | `#power-pill` (`.power-pill`) background. |
| `--power-fg` | `#8a4d00` | `#fcd34d` | `#power-pill` (`.power-pill`) text. |
| `--btn-bg` | `rgba(15, 23, 42, 0.05)` | `rgba(255, 255, 255, 0.07)` | `.action-btn` background and sort/clear button hover fill. |
| `--btn-bg-hover` | `rgba(15, 23, 42, 0.1)` | `rgba(255, 255, 255, 0.13)` | `.action-btn` hover background. |
| `--btn-fg` | `#1f2937` | `#e2e8f0` | `.action-btn` text color. |

## DOM hooks

### Root and body states

- `html[data-theme="dark"]` / `html[data-theme="light"]` — resolved theme mode for the active workspace (`ui/index.html`).
- `body.compact` — compact mode active (sidebar overlays on peek, `#toolbar` hidden).
- `body.sidebar-peek` — sidebar is currently revealed over the left edge in compact mode.
- `body.battery-saver` — Windows battery saver active (set on both `ui/index.html` and `ui/taskmanager.html`).

### Main chrome shell (`ui/index.html`)

- **Head & utilities:** `<style id="ws-theme">` (workspace theme variables written by `app.js`, placed right after `style.css` and before `<style data-mod>`), `#live-announcer` (`.sr-only`, `role="status"`, `aria-live="polite"`, `aria-atomic="true"` — visually hidden live region for screen-reader announcements; do not hide it with `display: none`), `.sr-only` (visually hidden utility class in `style.css`).
- **Shell & layout:** `#compact-hotzone`, `#shell`, `#sidebar`, `#sidebar-resizer` (`.sidebar-resizer`, `[role="separator"]`, `[aria-orientation="vertical"]`), `#workspace-stage`, `#content` (`.content-region`), `#menu-root` (`.menu-root`), `#overlay-root` (`.overlay-root`).
- **Workspace header:** `.sidebar-top`, `#workspace-header-btn` (`.workspace-header`, `[aria-haspopup="menu"]`, `[aria-expanded]`), `#workspace-icon` (`.workspace-icon`), `#workspace-name` (`.workspace-name`), `#agent-pill` (`.agent-pill`), `#workspace-chevron` (`.workspace-chevron`).
- **Tab sections:** `#essentials-section` (`.essentials-grid`), `#tabs-scroll` (`.tabs-scroll`, `[role="tree"]`), `#pinned-section` (`.tab-group`, `[role="group"]`), `#folders-section` (`.tab-group`, `[role="group"]`), `#regular-section` (`.tab-group`, `[role="group"]`).
- **Sidebar actions & footer:** `.sidebar-actions`, `#new-tab-btn` (`.new-tab-btn`), `#new-tab-icon`, `.sidebar-footer`, `#workspace-dots` (`.workspace-dots`, `[role="radiogroup"]`), `.sidebar-tools`, `#btn-mods`, `#btn-taskmgr`, `#btn-settings` (all `.icon-btn`).
- **Toolbar:** `#toolbar`, `.nav-controls`, `#btn-back`, `#btn-forward`, `#btn-reload`, `#url-bar-btn` (`.url-bar`), `#url-bar-icon` (`.url-bar-icon`), `#url-bar-text` (`.url-bar-text`), `.url-bar-shortcut`, `.toolbar-controls`, `#btn-split` (`[aria-haspopup="menu"]`, `[aria-expanded]`), `#btn-compact` (`[aria-pressed]`).
- **Content overlays:** `#split-layer` (`.split-layer`), `#glance-layer` (`.glance-layer`).

### Dynamic chrome elements (`ui/app.js`, `ui/icons.js`, `ui/menu.js`, `ui/panels.js`)

- **Tab rows:** `.tab-item[data-tab-id]` (`[role="treeitem"]`, `[aria-selected]`, `[aria-level]` `1`–`3`) with state classes `.active`, `.in-split`, `.sleep-frozen`, `.sleep-discarded`, `.dragging`, `.drop-before`, `.drop-after`. Children: `.tab-main`, `.favicon` / `.favicon-letter` or `.tab-spinner`, `.tab-title`, `.tab-indicators` (`.tab-audio`, `.sleep-dot.throttled`, `.sleep-dot.discarded`, `.sleep-frozen-icon`), `.tab-close`.
- **Section headers & dropzone:** `.section-header`, `.section-add-btn`, `.regular-dropzone` (`.drag-over`).
- **Folders:** `.folder-block[data-folder-id]` (`.nested` for nested child folders, `[role="none"]`), `.folder-row[data-folder-id]` (`.drag-over`, `[role="treeitem"]`, `[aria-expanded]`, `[aria-level]` `1`–`2`), `.folder-chevron`, `.folder-icon`, `.folder-name`, `.folder-count`, `.folder-children` (`[role="group"]`).
- **Essentials:** `.essential-tile[data-essential-id]` (`.active`).
- **Workspace switcher dots:** `.ws-dot[data-ws-id]` (`.active`, `[role="radio"]`, `[aria-checked]`).
- **Split view:** `.split-layer.layout-row` | `.layout-column` | `.layout-grid`, `.split-pane` (`.active`), `.split-pane-bar`, `.split-pane-title`, `.split-pane-body`, `.split-divider.vertical` | `.horizontal` (`[role="separator"]`, `[aria-orientation]`), `.split-grid-divider.vertical` | `.horizontal` (`[role="separator"]`, `[aria-orientation]`), `.split-close-btn`.
- **Glance preview:** `.glance-frame` (`[role="dialog"]`), `.glance-header`, `.glance-meta`, `.glance-title`, `.glance-url`, `.glance-actions`, `.glance-body`.
- **Icons:** `.icon` on all UI SVGs; `.icon-btn` (`.active`).
- **Menus (`ui/menu.js`):** `.menu-panel` (`.menu-submenu`, `[role="menu"]`), `.menu-header`, `.menu-sep` (`[role="separator"]`), `.menu-item` (`.danger`, `[role="menuitem"]` or `[role="menuitemcheckbox"][aria-checked]`; submenu triggers also set `[data-has-submenu="true"]`, `[aria-haspopup="menu"]`, `[aria-expanded]`), `.menu-item-icon`, `.menu-item-label`, `.menu-item-shortcut`, `.menu-item-arrow`.
- **Overlays & dialogs (`ui/panels.js`):** `.overlay-backdrop`, `.palette-dialog` (`[role="dialog"]`, `[aria-modal="true"]`, `.palette-input-row`, `.palette-search-icon`, `.palette-input`, `.palette-kbd`, `.palette-list[role="listbox"]`, `.palette-item[role="option"]` / `.selected` / `[aria-selected]`, `.palette-icon`, `.palette-item-text`, `.palette-item-title`, `.palette-item-sub`, `.palette-badge`, `.palette-empty`), `.modal-dialog` (`[role="dialog"]`, `[aria-modal="true"]`, `.modal-header`, `.modal-title`, `.modal-body`, `.modal-note`, `.modal-empty`, `.modal-actions`), `.setting-row` / `.mod-row`, `.setting-info` / `.mod-info`, `.setting-name` / `.mod-name`, `.setting-desc`, `.mod-preview`, `.switch` (`.on`, `[role="switch"]`, `[aria-checked]`, `.switch-thumb`), `.ws-form`, `.form-field`, `.form-label-row`, `.form-label`, `.form-value`, `.field-input`, `.field-select`, `.checkbox-wrap`, `.icon-picker-grid` (`[role="group"]` on theme presets), `.icon-pick-btn` (`.selected`, `[aria-pressed]`), `.color-fields-row`, `.color-chip-field`, `.segmented`, `.seg-btn` (`.selected`, `[data-mode]`, `[aria-pressed]`), `.btn-primary`, `.btn-secondary`, `.btn-subtle`.

### Task Manager (`ui/taskmanager.html` and `ui/taskmanager.js`)

- **Layout & header:** `.app`, `.topbar`, `.title-group`, `.title-mark`, `.title`, `#proc-count` (`.pill.count-pill`), `#power-pill` (`.pill.power-pill`), `.controls`, `.search-box`, `.search-icon`, `#filter-input`, `#filter-clear` (`.icon-clear`).
- **Summary cards:** `.summary-grid`, `.summary-card`, `.summary-label`, `.summary-value`, `.summary-sub`, plus metric IDs `#sum-cpu`, `#sum-procs`, `#sum-ws`, `#sum-priv`, `#sum-gpu-mem`, `#sum-gpu-eng`, `#sum-io`, `#sum-net`.
- **Table & rows:** `.table-shell`, `.table-wrap`, `#task-table`, `#task-body`, `#task-foot`, `.totals-row`, `#empty-state` (`.empty-state`).
- **Columns & sorting:** `th[data-col]` (`[aria-sort]`), `.sort-btn[data-sort]` (`.sort-num`), `.sort-arrow`, `.th-static`, `.sticky-col`, `.col-name`, `.col-kind`, `.col-sleep`, `.col-num`, `.col-spark`, `.col-actions`.
- **Dynamic row cells:** `tr[data-pid]`, `.name-text`, `.kind-badge`, `.sleep-badge` with `.sleep-live` | `.sleep-throttled` | `.sleep-frozen` | `.sleep-discarded`, `.num`, `.mono`, `.muted`, `.level-warn`, `.level-high`, `.sparkline`, `.action-group`, `.action-btn` (`.action-sleep`, `.action-wake`, `.action-kill`).
- **Totals row IDs:** `#tot-name`, `#tot-cpu`, `#tot-ws`, `#tot-priv`, `#tot-gpu-ded`, `#tot-gpu-sh`, `#tot-gpu-eng`, `#tot-io`, `#tot-net`, `#tot-spark`.

## Animation guidance

Follow Inertial's animation rules when adding motion in mods:

- Animate **only** `transform` and `opacity` (avoid animating `width`, `height`, `padding`, `box-shadow`, or `filter`).
- Keep durations within **120–160 ms** and use the built-in variables: `transition: transform var(--dur) var(--ease), opacity var(--dur) var(--ease);` (default `--dur: 140ms`, `--ease: cubic-bezier(.2, .8, .2, 1)`).
- Respect reduced motion and battery saver: Inertial sets `--dur: 0ms` and disables transitions/animations under `@media (prefers-reduced-motion: reduce)` and `body.battery-saver`. Do not override those with `!important` transitions or keyframe animations.

## Accessibility guidance

- Do not remove `:focus-visible` outlines; customize their color with `--focus-ring` instead.
- Keep text contrast for `--fg` and `--muted` against `--sidebar-bg` (over `--ws-gradient`) at WCAG AA or better, and do not hide `#live-announcer` with `display: none`.

## Starter example mods

Three ready-to-use examples live in `ui/mods-examples/` — copy any of them into `%APPDATA%\Inertial\mods\` to try or customize:

- **`ui/mods-examples/minimal-sidebar.css`** — Tightens sidebar width (`--sidebar-width: 224px !important`), tab height (`28px`), and padding; visually hides section headers (revealing the folder header on keyboard focus so the Create Folder button stays reachable) and hides the "New Tab" text label while keeping the button accessible; softens the footer tool icons until hover or keyboard focus.
- **`ui/mods-examples/larger-tabs.css`** — Increases `--tab-height` (`42px`), tab and folder text sizes, icon sizes (`18px`), favicons (`20px`), essentials tiles (`48px`), and the New Tab button for easier scanning and touch/pointer targets.
- **`ui/mods-examples/no-gradient.css`** — Replaces the workspace gradient with a flat theme-aware background (`--ws-gradient: var(--bg) !important`) and turns off the surface grain overlay (`--grain: 0 !important` and `body::before { display: none; }`).
