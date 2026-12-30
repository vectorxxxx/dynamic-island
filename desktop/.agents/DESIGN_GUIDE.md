# Dynamic Island — Design Guide

Distilled from the **Apple** design system and adapted for a dark, glassy desktop
overlay. Source tokens live in [`src/styles/theme.css`](../src/styles/theme.css)
and [`tailwind.config.js`](../tailwind.config.js).

## Visual core

A small, reverent surface that retreats until it has something to say. Pure
reductive minimalism: one dark glass capsule, tight typography, a single blue
accent for interaction, and iOS system colors used **only** for the status
light. Motion is the personality — a fluid spring morph between a compact pill
and an expanded panel, exactly like the iOS Dynamic Island.

### Key tokens

- Surface: dark glass `rgba(20,20,22,0.66)` + `backdrop-filter: blur(28px) saturate(180%)`
- Hairline border: `rgba(255,255,255,0.10)` (Apple rarely uses borders; this one is barely-there)
- Shadow: one soft, diffused drop — `0 12px 44px rgba(0,0,0,0.5)` + inset top highlight
- Text: primary `rgba(255,255,255,0.96)`, secondary `0.62`, tertiary `0.40`
- Accent (interactive only): Apple Blue `#0071e3`, bright blue on dark `#2997ff`
- Status light (ONLY here): green `#30d158`, amber `#ffd60a`, red `#ff453b`
- Radii: island `26px`, pill = half-height, card `14px`, CTA pill `980px`
- Type: Inter → SF Pro → Segoe UI Variable, negative tracking `-0.374px`

## Do's

- Keep the chromatic budget tiny: blue for interaction, RGB only for the traffic light.
- Use one soft shadow or none. Elevation comes from blur + contrast, not stacked shadows.
- Tight headline line-heights; tabular-nums for clocks, timers, and durations.
- Let the spring morph carry the delight; fade content during the size change.
- Pill (980px) radius for CTAs like "Connect agents".
- Scrollable containers must hide visible scrollbars (`scrollbar-width: none`, `::-webkit-scrollbar { display: none }`) while preserving smooth scrolling and subtle top/bottom fade masks when clipped.

## Don'ts

- No extra accent colors, gradients on text, or textures on the surface.
- No heavy/multiple shadows, no thick borders.
- No font weights above 700; most text is 400/500/600.
- Don't center body copy; only the compact label and section headers center.
- Don't block clicks: everything outside the island stays click-through.

## AI page-builder prompt

> Build a compact, dark "glass" capsule centered at the top of a transparent
> surface. Background `rgba(20,20,22,0.66)` with `backdrop-filter: blur(28px)
> saturate(180%)`, a 1px `rgba(255,255,255,0.10)` hairline border, one soft
> shadow `0 12px 44px rgba(0,0,0,0.5)`, radius equal to half its height.
> Typography is Inter/SF/Segoe UI Variable with `-0.374px` tracking; primary
> text `rgba(255,255,255,0.96)`, secondary `0.62`. The only saturated colors are
> a status dot (green `#30d158` working, amber `#ffd60a` waiting, red `#ff453b`
> error) and an interactive blue `#2997ff`. On hover it springs open into a
> 384px-wide panel (radius 26px) with sections labeled in 10.5px uppercase
> tertiary text. Animate the size morph with a spring (stiffness 420, damping
> 34) and crossfade the inner content. Use tabular-nums for all time values.
