import type { SpeedSample } from "./speed-history"

export function speedPaths(
  samples: SpeedSample[],
  xAt: (time: number) => number,
  yAt: (speed: number) => number,
  bottom: number
) {
  const strokes: string[] = []
  const areas: string[] = []
  let segment = ""
  let firstX = 0
  let previousX = 0
  let previousY = 0

  function finishSegment() {
    if (previousX > firstX && segment) {
      strokes.push(segment)
      areas.push(segment + `V${bottom}H${firstX}Z`)
    }
    segment = ""
  }

  for (const { time, bytesPerSecond } of samples) {
    if (bytesPerSecond === null) {
      finishSegment()
      continue
    }

    const x = xAt(time)
    const y = yAt(bytesPerSecond)
    if (segment) {
      const middle = (previousX + x) / 2
      // Flat tangents join at each measured value and stay within its range.
      segment += `C${middle} ${previousY} ${middle} ${y} ${x} ${y}`
    } else {
      segment = `M${x} ${y}`
      firstX = x
    }
    previousX = x
    previousY = y
  }

  finishSegment()
  return { line: strokes.join(""), area: areas.join("") }
}
