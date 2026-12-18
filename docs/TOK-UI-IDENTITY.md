# tok-ui visual identity

Erin, 2026-12-16: RustyIDE first, then identity — designed
inside the designer that generates tok-ui components.
Palette direction, her words: *"vibrant blues and purples
for highlighted items, softer ones for accent color and
greys to black for dark mode, same for light mode except
that's whites to dark greys"* — refined same day:
*"active selected whatever should always be a softer
color so hover over is the vibrant color and greyed
outline is the non active color."*

Tokens live in code as the single source of truth:
`crates/rustide-core/src/identity.rs`. Icon:
`docs/assets/tok-ui-icon.svg`.

## Wordmark

- Always lowercase: **tok-ui**. Never Tok-UI, TokUI, or
  TOK UI in prose. (The designer badge `TOK-UI` is the
  uppercase badge convention shared with GTK/Qt/COSMIC.)
- Lockup: vibrant-purple dot + `tok-ui` — `● tok-ui`.
  The dot is the identity mark; it also stands alone as
  the icon's centre.
- Purple means tok-ui. Blue stays Pluto/RustyIDE chrome.
  If it's purple, it's tok-ui; don't spend purple on
  generic decoration.

## Colour tokens

## State colours

| State | Colour |
|---|---|
| Non-active | greyed outline, neutral face |
| Active / selected | **softer** blue or purple |
| Hover | **vibrant** blue or purple |

The vibrant hover pair is shared by both modes; surfaces
and softer accents adapt per mode.

| Token | Hex | Use |
|---|---|---|
| hover-purple | `#B44DFF` | hover state, icon dot core |
| hover-blue | `#3E88FF` | hover state, focus rings |
| accent-purple (dark) | `#CF7DFF` | active/selected, badge, canvas title, glyphs/headings on dark |
| accent-blue (dark) | `#A1C0EB` | active/selected, guides, secondary marks on dark |
| accent-purple (light) | `#9B4DCA` | softer purple deepened for white |
| accent-blue (light) | `#2F6FD0` | softer blue deepened for white |
| on-hover | `#161616` | text on vibrant hover fills (near-black; white fails) |
| outline (dark) | `#5A5A5A` | non-active greyed outline |
| outline (light) | `#B9C0CA` | non-active greyed outline |
| on-purple | `#2E2E2E` | text on the softer purple |

### Dark mode — greys to black

| Token | Hex | Use |
|---|---|---|
| deep | `#161616` | deepest surface, sunken wells, status |
| surface | `#2E2E2E` | base surface / form background |
| raised | `#434343` | raised control face, hover |
| text | `#FFFFFF` | primary text |
| muted | `#BEBEBE` | secondary text |

### Light mode — whites to dark greys

| Token | Hex | Use |
|---|---|---|
| deep | `#FFFFFF` | base surface |
| surface | `#F4F6F8` | panel surface |
| raised | `#E4E7EC` | raised control face, hover |
| text | `#2B2B2B` | primary text (dark grey, never pure black) |
| muted | `#5A5A5A` | secondary text |

## Component look

Same Gambas-look rules as the RustyIDE designer, in
identity colours:

- **Buttons raised**: light top/left bevel, dark
  bottom/right, `raised` face, greyed outline when
  non-active. Primary/active button carries the softer
  purple fill with dark text; hover goes vibrant.
- **Entries sunken**: dark well (`deep`), inverse bevel.
- **Frames**: caption text on an etched border line.
- **Check/radio**: sunken square/circle, softer mark when active.
- **Selected/active**: softer blue or purple fill or
  outline. **Hover**: vibrant. **Non-active**: greyed
  outline only.
- **Focus**: vibrant-blue ring.
- Radius **4px** on badges, cards, buttons, tabs (Erin,
  2026-12-17: step away from the pill/capsule look). Spacing
  scale **4 / 8 / 16px**. Nothing pill-round except the
  dot; nothing sharp-cornered except sunken wells (3px).

## Icon

`docs/assets/tok-ui-icon.svg`: a raised component tile on
Pluto dark, sunken entry line, vibrant-purple identity
dot with vibrant-purple core, softer-blue selection
corner. Reads at 16px as "dark tile, purple dot".

## Where it shows in RustyIDE

- Designer header: `● TOK-UI` badge, softer-purple
  fill, dark text.
- Designer canvas (tok-ui target): softer-purple title
  strip with dot, purple form border.
- Wizard Tok card: softer-purple glyph and selected
  border/fill, vibrant-purple hover, greyed outline
  when non-active (every card: hover vibrant blue).
- All Tools (tok-ui): `● All Tools — tok-ui` heading in
  softer accent purple.
- Scaffold sample form: dark surface, softer-purple
  Hello button.

## Do / don't

- Do keep the wordmark lowercase with its dot.
- Do reserve vibrant fills for hover; softer for active/selected; greyed outline for non-active.
- Do use near-black text on vibrant hover fills, dark text on softer fills.
- Don't put white text on the purple (contrast fails).
- Don't use Ubuntu purple/orange, or any purple that
  isn't in the token table.
- Don't recolour authored form controls to identity
  colours — user colours are user data.
- Don't move designer layout for identity; identity is
  paint, not placement.

## Type

- **Tok Mono** is the identity monospace (Erin,
  2026-12-16): dotted zero, 1/l/I/| all unlike,
  rn ≠ m, designed to read in photos of a screen.
  Spec: `docs/TOK-FONT.md`; specimen:
  `docs/assets/tok-mono.svg`; data:
  `crates/rustide-core/src/tok_font.rs`. Not a TTF
  yet — stroke data + tested bitmap rasterizer.
- Wordmark and badge samples set in Tok Mono when a
  rasterizer is at hand; otherwise any monospace.
