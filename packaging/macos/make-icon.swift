#!/usr/bin/env swift
import AppKit

// Deterministic vector artwork rendered locally; no external assets or runtime dependencies.
let directory = URL(fileURLWithPath: CommandLine.arguments[1])
try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
for points in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let pixels = points * scale
        let image = NSImage(size: NSSize(width: pixels, height: pixels))
        image.lockFocus()
        let transform = AffineTransform(scale: CGFloat(pixels) / 1024)
        (transform as NSAffineTransform).concat()
        let background = NSBezierPath(roundedRect: NSRect(x: 72, y: 72, width: 880, height: 880), xRadius: 192, yRadius: 192)
        NSGradient(starting: NSColor(calibratedRed: 0.15, green: 0.57, blue: 1, alpha: 1),
                   ending: NSColor(calibratedRed: 0.12, green: 0.28, blue: 0.85, alpha: 1))!.draw(in: background, angle: -90)
        NSColor.white.setFill()
        let cloud = NSBezierPath()
        cloud.appendOval(in: NSRect(x: 206, y: 415, width: 270, height: 270))
        cloud.appendOval(in: NSRect(x: 359, y: 499, width: 335, height: 335))
        cloud.appendOval(in: NSRect(x: 568, y: 415, width: 250, height: 250))
        cloud.appendRect(NSRect(x: 340, y: 415, width: 345, height: 190))
        cloud.fill()
        NSColor.white.setStroke()
        let arrow = NSBezierPath()
        arrow.lineWidth = 56; arrow.lineCapStyle = .round; arrow.lineJoinStyle = .round
        arrow.move(to: NSPoint(x: 512, y: 453)); arrow.line(to: NSPoint(x: 512, y: 246))
        arrow.move(to: NSPoint(x: 397, y: 353)); arrow.line(to: NSPoint(x: 512, y: 238)); arrow.line(to: NSPoint(x: 627, y: 353))
        arrow.stroke()
        image.unlockFocus()
        let representation = NSBitmapImageRep(data: image.tiffRepresentation!)!
        let name = "icon_\(points)x\(points)" + (scale == 2 ? "@2x" : "") + ".png"
        try representation.representation(using: .png, properties: [:])!.write(to: directory.appendingPathComponent(name))
    }
}
