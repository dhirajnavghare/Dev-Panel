# DevPanel Design System

DevPanel's visual language combines native macOS clarity, calm neutral surfaces, crisp SF Pro / SF Mono typography, restrained semantic color, and accessible icon+label status signaling.

## 1. Typography

Loaded dynamically from macOS system fonts (`/System/Library/Fonts/SFNS.ttf` and `/System/Library/Fonts/SFNSMono.ttf`) with `egui`'s bundled fonts retained as fallback for special Unicode glyphs. No proprietary font files are redistributed in the repository.

| Token | Size | Family | Usage |
|---|---|---|---|
| `TEXT_HERO` | `24 pt` | Proportional | Overview greeting |
| `TEXT_TITLE` | `18 pt` | Proportional (Strong) | Page headers |
| `TEXT_SECTION` | `14.5 pt` | Proportional (Strong) | Card & section titles |
| `TEXT_BODY` | `13 pt` | Proportional | Primary UI text, navigation, buttons (matches macOS HIG sidebar standard) |
| `TEXT_META` | `12 pt` | Proportional | Descriptions, subtitles, helper text (minimum body readability floor) |
| `TEXT_CAPTION` | `11 pt` | Proportional (Strong) | Uppercase section headers & keyboard badges only |
| `TEXT_MONO` | `12 pt` | Monospace (`SF Mono`) | Commands, ports, PIDs, paths, logs, JSON snippets |

## 2. Color Tokens (WCAG AA Contrast Conscious)

### Dark Theme (Default)
| Token | RGB / Hex | Purpose |
|---|---|---|
| `bg_canvas` | `#121418` | Primary workspace backdrop |
| `bg_sidebar` | `#181B21` | Leading navigation sidebar |
| `bg_card` | `#1E222A` | Elevated cards, tables, modals |
| `bg_elevated` | `#252A34` | Secondary interactive surfaces / hover |
| `bg_input` | `#16191F` | Inputs, code blocks, log viewer surface |
| `border` | `#2F3542` | Hairline 1px separators and card borders |
| `border_strong` | `#3F4758` | Focused or emphasized dividers |
| `text_primary` | `#EEF1F6` | Headings & primary identifiers |
| `text_secondary` | `#BCC5D4` | Supporting labels & descriptions |
| `text_muted` | `#94A0B4` | Metadata & placeholders (high legibility on `#1E222A`) |
| `accent` | `#3B82F6` | Primary CTA & active selection (restrained usage) |

### Light Theme
| Token | RGB / Hex | Purpose |
|---|---|---|
| `bg_canvas` | `#F5F6F8` | Primary workspace backdrop |
| `bg_sidebar` | `#EBEEF2` | Leading navigation sidebar |
| `bg_card` | `#FFFFFF` | Elevated cards, tables, modals |
| `bg_elevated` | `#F0F2F6` | Secondary interactive surfaces / hover |
| `bg_input` | `#F8F9FB` | Text fields & subtle wells |
| `bg_drawer` | `#181B22` | Log viewer stays high-contrast dark for ANSI colors |
| `border` | `#D7DCE5` | Hairline 1px separators |
| `border_strong` | `#BDC5D3` | Focused dividers |
| `text_primary` | `#171B22` | Headings & primary labels |
| `text_secondary` | `#434D5F` | Descriptions & secondary values |
| `text_muted` | `#5B667A` | Metadata & captions |
| `accent` | `#2563EB` | Primary CTA & active selection |

### Semantic Status Colors (Always Paired With Icon + Label)
- **Running / Healthy / OK**: Emerald (`#34D399` dark / `#0E8A5E` light) + solid circle/check icon
- **Starting / Stopping / Review / Warning**: Amber (`#FBBF24` dark / `#B46908` light) + spinner/warning icon
- **Failed / Crashed / Blocked / Danger**: Coral Red (`#F87171` dark / `#C92F2F` light) + cross/alert icon
- **Running Externally / Info / Port**: Sky Blue (`#38BDF8` dark / `#0B74B8` light) + info/link icon
- **Stopped / Inactive**: Neutral Slate (`text_muted`) + hollow circle icon

## 3. Spacing & Radius Scale

- `SPACE_XS = 4.0`, `SPACE_SM = 8.0`, `SPACE_MD = 12.0`, `SPACE_LG = 16.0`, `SPACE_XL = 24.0`
- Card radius: `10 pt` (`CornerRadius::same(10)`), inner padding `16 pt`
- Button / input radius: `7 pt` (`CornerRadius::same(7)`)
- Badge / pill radius: `12 pt`
- Modal radius: `12 pt`
- Sidebar fixed width: `236 pt`

## 4. Reusable Components (`crates/devpanel-ui/src/design_system.rs`)

- **Vector Icons (`Icon`)**: Crisp painter-rendered geometric icons (no inconsistent emoji/unicode glyphs): `Overview`, `Projects`, `Services`, `Ports`, `Activity`, `Settings`, `Search`, `Plus`, `Play`, `Stop`, `Restart`, `ExternalLink`, `Logs`, `Check`, `Alert`, `Shield`, `Terminal`, `Folder`, `Copy`, `Refresh`, `Command`, `QrCode`, `Heart`, `Clock`, `Cpu`, `Wrench`, `Trash`, `Edit`, `Close`.
- **Navigation (`nav_item`)**: Fixed-height macOS sidebar rows with active soft-accent pill, icon, 13pt label, optional count badge, tooltip, and `AccessKit` button role.
- **Buttons**: `primary_button`, `secondary_button`, `ghost_button`, `danger_button`, `icon_button` (with tooltip + `AccessKit` label).
- **Status (`status_badge`, `pill_badge`)**: Always combines vector glyph + readable label (never color alone).
- **Surfaces**: `card`, `subtle_panel`, `metric_tile`, `segmented_tabs`, `section_header`.
- **States**: `empty_state`, `error_banner` (What happened / Why / What to do next + collapsible Technical Details), `loading_pill`.
- **Controls**: `search_field`, `kbd_chip`, `form_row` (label + description + control).
