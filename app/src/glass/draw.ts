// Canvas2D helpers for the layer beneath the glass (Liquid Glass UI, MIT, see LICENSE). Coordinates are CSS px.

function roundRect(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  const rr = Math.max(0, Math.min(r, w / 2, h / 2))
  ctx.beginPath()
  ctx.roundRect(x, y, Math.max(w, 0), Math.max(h, 0), rr)
}

/** Slider-style track: flat inactive pill plus a flat accent fill ending at `fillEnd`. */
export function drawTrack(
  ctx: CanvasRenderingContext2D,
  o: {
    x: number
    y: number
    length: number
    height: number
    fillEnd: number
    track: string
    accent: string
    fillOpacity: number
  },
) {
  const { x, y, length, height, fillEnd } = o
  roundRect(ctx, x, y - height / 2, length, height, height / 2)
  ctx.fillStyle = o.track
  ctx.fill()

  const end = Math.max(x + height, fillEnd)
  if (fillEnd <= x || o.fillOpacity <= 0) return
  ctx.save()
  ctx.globalAlpha = o.fillOpacity
  roundRect(ctx, x, y - height / 2, end - x, height, height / 2)
  ctx.fillStyle = o.accent
  ctx.fill()
  ctx.restore()
}
