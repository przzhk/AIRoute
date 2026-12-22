import { useEffect, useRef } from 'react'

import type { GlassViewHandle, GlassViewSpec } from './runtime'

/**
 * Registers a canvas with the glass renderer (Liquid Glass UI, MIT, see LICENSE). The spec is read fresh
 * every frame, so callers keep animation state in refs and simply return a new spec.
 *
 * `redrawKey` names what the picture depends on in React: a new render with the same key draws nothing,
 * so the GPU rests. Theme, screen scale, window size and the cursor are watched by the renderer itself.
 */
export function useGlassCanvas(spec: GlassViewSpec, redrawKey: string) {
  const canvasRef = useRef<HTMLCanvasElement>(null)
  const specRef = useRef(spec)
  specRef.current = spec
  const handle = useRef<GlassViewHandle | null>(null)

  useEffect(() => {
    const canvas = canvasRef.current
    if (!canvas) return
    let disposed = false
    // The renderer loads lazily: it is the control's own chunk, fetched when one is on the page.
    import('./runtime')
      .then(({ getGlassRuntime }) => getGlassRuntime())
      .then((runtime) => runtime.createView(canvas, () => specRef.current))
      .then((view) => {
        if (disposed) view.dispose()
        else handle.current = view
      })
      .catch((error) => console.warn('Liquid glass renderer unavailable', error))
    return () => {
      disposed = true
      handle.current?.dispose()
      handle.current = null
    }
  }, [])

  useEffect(() => {
    handle.current?.invalidate()
  }, [redrawKey])

  return canvasRef
}
