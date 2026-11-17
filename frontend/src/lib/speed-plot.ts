import type { SpeedSample } from "./speed-history"

export function speedPaths(
  samples: SpeedSample[],
  xAt: (time: number) => number,
  yAt: (speed: number) => number,
  bottom: number
) {
  const strokes: string[] = []
  const areas: string[] = []
  const ranges: string[] = []
  let upper: string[] = []
  let lower: string[] = []
  let segment = ""
  let firstX = 0
  let previousX = 0
  let previousY = 0

  function finishSegment() {
    if (upper.length > 1)
      ranges.push(`M${upper.join("L")}L${lower.reverse().join("L")}Z`)
    upper = []
    lower = []
    if (previousX > firstX && segment) {
      strokes.push(segment)
      areas.push(segment + `V${bottom}H${firstX}Z`)
    }
    segment = ""
  }

  for (const {
    time,
    bytesPerSecond,
    minBytesPerSecond,
    maxBytesPerSecond,
  } of samples) {
    if (bytesPerSecond === null) {
      finishSegment()
      continue
    }

    const x = xAt(time)
    const y = yAt(bytesPerSecond)
    upper.push(`${x} ${yAt(maxBytesPerSecond ?? bytesPerSecond)}`)
    lower.push(`${x} ${yAt(minBytesPerSecond ?? bytesPerSecond)}`)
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
  return {
    line: strokes.join(""),
    area: areas.join(""),
    range: ranges.join(""),
  }
}
