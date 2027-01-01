---
name: unslop
description: Turns vibecoded, AI-looking UI into a designed interface with its own character. Finds a direction from the product itself, then fixes spacing, color, icons, copy, type, layout, details, visuals and motion in that order, and can generate a real hero visual with an image tool when one is available. Use when the user asks to unslop, polish, clean up or redesign a screen so it stops looking AI-generated, or when a UI shows the usual tells like purple gradients, glows, gradient text, emoji labels, "New ✨" badges, glossy blobs, uppercase tracked labels, pulsing elements or uneven spacing. Works on React, Tailwind, HTML and CSS, for dashboards, apps and landing pages.
license: CC-BY-4.0
metadata:
  author: Damir Sokolovsky
  x: https://x.com/heydamir
  site: https://heydamir.design/unslop
---

# Unslop

unslop was created by Damir Sokolovsky ([@heydamir](https://x.com/heydamir)), who started the Unslopping series on X. It is licensed under CC BY 4.0, so keep this credit in any copy or adaptation.

Vibecoded UI fails in the same predictable ways. Every surface glows, every label has an emoji, spacing is whatever the model typed that day, and the copy shouts. Unslopping fixes the craft and keeps the product. The features, content and order of sections stay. What changes is that every size, color, word and image becomes deliberate.

Removing slop is only half the job. A screen that is clean but could belong to any product is the next template. Every run ends with a screen that only this product could have.

The difference between slop and craft is where the richness goes. Slop spreads color and effects over the chrome, the backgrounds, buttons, borders and labels. Craft keeps the chrome quiet and puts the richness into one or two moments of content that people remember, like a rendered object, a beautiful chart or an image from the product's world.

Work like a designer doing a redline pass, one layer at a time, across the whole screen.

## What good looks like

- **One bright element.** Each screen has one polished thing that carries the color and the craft, a rendered object, a painted scene or a rich chart. Everything around it is quiet, so it reads instantly.
- **Quiet chrome.** Navigation, buttons and text use the tinted neutrals and one accent. Nothing glows, nothing competes with the bright element.
- **A clear idea.** You can say in one sentence what the visual shows and why it belongs to this product.
- **Text on calm space.** The headline sits on a part of the image or layout that was left empty for it, short and specific, with one primary and one secondary action and nothing stacked under them.
- **Real product, real material.** Previews look like the real app with plausible data, and objects look like real things with weight, light and shadow.

Which visual styles tend to work, and which fail, is in [references/visuals.md](references/visuals.md). Finished examples to learn from are in [references/refs.md](references/refs.md), and code treatments like drawing an image in glyphs are in [references/effects.md](references/effects.md).

## Run it

1. **Look at the screen.** Find the files that render it. If you can run the app or open the file in a browser and take a screenshot, do it, so you judge what people see and not only the code.
2. **Audit.** Go through [references/signs.md](references/signs.md) and list every sign you find, one line each with where it lives.
3. **Decide how much to change.** Read the audit honestly before planning anything: Heavy slop (full process), Light slop (polish mode), or No slop.
4. **Set the direction and stop.** Write the five lines described below. Show the audit and the direction to the user and wait for their answer before editing, unless the user already said to proceed.
5. **Fix in nine passes, in order.** Spacing -> Color -> Icons -> Copy -> Type -> Layout -> Details -> Visuals -> Motion.
6. **Check.** Run the checklist at the end of this file, render again and compare with the audit list.
7. **Report** the direction, a few lines per pass about what changed, and any visual prompts.

Exact values for every pass live in [references/tokens.md](references/tokens.md).

## Direction

Before touching anything, write five short lines derived from the product itself:
- **Product.** What it does and for whom, in one plain sentence.
- **Character.** Two or three concrete words (never generic words like clean, modern, sleek, minimal, premium).
- **World.** The place or material the product naturally belongs to.
- **Moments.** One or two places where the screen gets rich color, material and detail.
- **Signature.** One small detail only this product would have, used consistently.

## 1. Spacing
- Everything sits on a 4px grid. Same thing, same size. Space shows grouping. Things line up in columns.
- Padding follows density (compact panels 16, cards 20 to 24, page edges 24 to 32). Remove arbitrary one-off pixel values.

## 2. Color
- Build from one neutral ramp tinted toward the world (graphite, warm, or ink). Three text roles: primary, secondary, muted.
- One accent used rarely in chrome (4.5:1 contrast). Moments carry rich domain color.
- Remove hue gradients on surfaces, gradient text, colored glows/shadows, radial washes, and neon borders.
- Borders are quiet hairlines (primary text at 6–10% opacity). Dark theme depth comes from surface steps + hairlines.

## 3. Icons
- Zero emoji as icons or label decorations. Use one line icon set (Lucide), consistent size (16–18px) and stroke (1.5), tinted to text role.

## 4. Copy
- Plain, specific labels. No exclamation marks, no greeting headlines, no hype words, no trailing periods on short strings, no unverified claims.

## 5. Type
- One interface family + optional mono partner for figures/meta. Weights 400–500 (600 rare max). Hierarchy via size and color.
- Sentence case everywhere (no tracked uppercase labels). `tabular-nums` for all numeric readouts. No italic emphasis.

## 6. Layout
- Real desktop app proportions filling the viewport. Quiet navigation. Clear visual hierarchy and optical balance.

## 7. Details
- Nested radius (`inner = outer - padding`, min 4px). Quiet mono counts/meta instead of glowing pills.
- Charts on muted grid with mono labels, one primary chart hierarchy, stat cards show crisp numbers without decorative filler sparklines.

## 8. Visuals
- Zero decorative filler (no orbs, glowing grids, holograms). Moments come from real product views (3D sensor viewport, real telemetry charts).

## 9. Motion
- Purposeful, restrained motion only (`cubic-bezier(0.22, 1, 0.36, 1)`, 120–220ms). No idle pulsing/pinging or bouncy springs.

## Checklist
- [ ] The direction is written and every pass follows it
- [ ] Every spacing value is on the 4px scale and equal things have equal sizes
- [ ] Icons, labels and numbers each sit in one aligned column
- [ ] One tinted neutral ramp, three text roles, one accent with enough contrast
- [ ] No hue gradients, gradient text, glows, colored shadows or color blobs
- [ ] No emoji left in the interface
- [ ] One icon set at one size and stroke
- [ ] Weights 400 to 600, no uppercase tracked labels, no italic, no negative tracking on small text
- [ ] No exclamation marks, no trailing periods on short strings, no hype words
- [ ] Numbers in one format with tabular figures
- [ ] Nested radii add up
- [ ] No looping or bouncy motion
- [ ] Template check passed (distinctly belongs to this product)
