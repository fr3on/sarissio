// Draws the installer window's background into the folder given, at both screen densities.
// Circuit traces ending in rings, with a soft blue light: kept clear of the two icons.
import AppKit

@main
struct Background {
    static let size = NSSize(width: 660, height: 400)

    static func main() throws {
        let folder = URL(fileURLWithPath: CommandLine.arguments[1])
        for scale in [1, 2] {
            let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(size.width) * scale, pixelsHigh: Int(size.height) * scale, bitsPerSample: 8,
                                          samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
            bitmap.size = size
            NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
            draw()
            NSGraphicsContext.current?.flushGraphics()
            try bitmap.representation(using: .png, properties: [:])!.write(to: folder.appendingPathComponent(scale == 1 ? "bg.png" : "bg@2x.png"))
        }
    }

    /// Points are given from the top left, as the window is laid out.
    static func p(_ x: CGFloat, _ y: CGFloat) -> NSPoint { NSPoint(x: x, y: size.height - y) }

    static func draw() {
        let all = NSRect(origin: .zero, size: size)
        NSColor.white.setFill()
        all.fill()
        let blue = NSColor(srgbRed: 0.36, green: 0.55, blue: 0.98, alpha: 1)
        NSGradient(colors: [blue.withAlphaComponent(0.11), blue.withAlphaComponent(0)])!
            .draw(fromCenter: p(360, 120), radius: 0, toCenter: p(360, 120), radius: 260, options: [])

        let line = NSColor(srgbRed: 0.82, green: 0.83, blue: 0.86, alpha: 1)
        // Each trace starts at an edge; the last point gets the ring.
        let traces: [[(CGFloat, CGFloat)]] = [
            [(92, 0), (92, 62), (34, 62), (34, 118), (66, 118)],
            [(212, 0), (212, 40), (266, 40), (266, 84)],
            [(470, 0), (470, 30), (548, 30), (548, 96)],
            [(660, 62), (590, 62), (590, 128), (532, 128)],
            [(660, 214), (600, 214), (600, 286), (562, 286)],
            [(0, 268), (74, 268), (74, 322), (118, 322)],
            [(206, 400), (206, 344), (268, 344), (268, 316)],
            [(410, 400), (410, 356), (500, 356), (500, 318)],
        ]
        for trace in traces {
            let path = NSBezierPath()
            path.lineWidth = 1
            path.move(to: p(trace[0].0, trace[0].1))
            trace.dropFirst().forEach { path.line(to: p($0.0, $0.1)) }
            line.setStroke()
            path.stroke()
            let end = p(trace.last!.0, trace.last!.1)
            let ring = NSBezierPath(ovalIn: NSRect(x: end.x - 3.5, y: end.y - 3.5, width: 7, height: 7))
            NSColor.white.setFill()
            ring.fill()
            ring.stroke()
        }
        // Two rows of faint squares between the icons and the top.
        let strengths: [CGFloat] = [0.14, 0.11, 0.07, 0.06, 0.06, 0.1, 0.12, 0.17]
        for (i, strength) in strengths.enumerated() {
            blue.withAlphaComponent(strength).setFill()
            let at = p(296 + CGFloat(i % 4) * 18, 92 + CGFloat(i / 4) * 18)
            NSBezierPath(roundedRect: NSRect(x: at.x, y: at.y, width: 11, height: 11), xRadius: 2, yRadius: 2).fill()
        }
        // The way from the app to Applications.
        let arrow = NSBezierPath()
        arrow.lineWidth = 2
        arrow.lineCapStyle = .round
        arrow.move(to: p(286, 200))
        arrow.line(to: p(374, 200))
        arrow.move(to: p(362, 189))
        arrow.line(to: p(374, 200))
        arrow.line(to: p(362, 211))
        NSColor(white: 0.62, alpha: 1).setStroke()
        arrow.stroke()
    }
}
