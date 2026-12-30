type Bounds = Pick<DOMRect, "left" | "top" | "width" | "height">;
type Rect = { x: number; y: number; w: number; h: number };
type Regions = { island: Rect; banner: Rect | null; satellite: Rect | null };

function rect(bounds?: Bounds | null): Rect | null {
  return bounds ? { x: bounds.left, y: bounds.top, w: bounds.width, h: bounds.height } : null;
}

export function hitRegions(r: Bounds, compact: boolean, banner?: Bounds | null, satellite?: Bounds | null): Regions {
  // Large padding on the compact pill would intercept tabs in the browser underneath.
  const pad = compact ? 2 : 12;
  return {
    island: {
      x: Math.max(0, r.left - pad),
      y: Math.max(0, r.top - pad),
      w: r.width + pad * 2,
      h: r.height + pad + Math.min(pad, r.top),
    },
    banner: rect(banner),
    satellite: rect(satellite),
  };
}

function changed(a: Rect | null, b: Rect | null) {
  if (!a || !b) return a !== b;
  return Math.abs(a.x - b.x) > 0.5 || Math.abs(a.y - b.y) > 0.5
    || Math.abs(a.w - b.w) > 0.5 || Math.abs(a.h - b.h) > 0.5;
}

export function regionsChanged(previous: Regions | undefined, next: Regions) {
  return !previous || changed(previous.island, next.island)
    || changed(previous.banner, next.banner) || changed(previous.satellite, next.satellite);
}
