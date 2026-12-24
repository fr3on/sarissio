import AppKit

/// The Sarissio mark: a circle cut in two along a slant. Drawn from the same curves as the web app's.
func markPath(in size: CGFloat) -> NSBezierPath {
    let path = NSBezierPath()
    // The curves are written on a 24-point square with y downwards.
    func p(_ x: CGFloat, _ y: CGFloat) -> NSPoint { NSPoint(x: x * size / 24, y: (24 - y) * size / 24) }
    func curve(_ a: NSPoint, _ b: NSPoint, _ c: NSPoint) { path.curve(to: c, controlPoint1: a, controlPoint2: b) }
    path.move(to: p(12, 2.5))
    curve(p(6.75, 2.5), p(2.5, 6.75), p(2.5, 12))
    curve(p(2.5, 14.08), p(3.17, 16), p(4.3, 17.56))
    path.line(to: p(17.56, 4.3))
    curve(p(16, 3.17), p(14.08, 2.5), p(12, 2.5))
    path.close()
    path.move(to: p(19.7, 6.44))
    path.line(to: p(6.44, 19.7))
    curve(p(8, 20.83), p(9.92, 21.5), p(12, 21.5))
    curve(p(17.25, 21.5), p(21.5, 17.25), p(21.5, 12))
    curve(p(21.5, 9.92), p(20.83, 8), p(19.7, 6.44))
    path.close()
    return path
}

func markImage(_ size: CGFloat, color: NSColor = .black) -> NSImage {
    let image = NSImage(size: NSSize(width: size, height: size), flipped: false) { _ in
        color.setFill()
        markPath(in: size).fill()
        return true
    }
    image.isTemplate = color == .black // the menu bar colours a template itself
    return image
}

/// The app's icon: the white mark on a near-black rounded square, as in the browser tab.
func iconImage(_ size: CGFloat) -> NSImage {
    NSImage(size: NSSize(width: size, height: size), flipped: false) { _ in
        let tile = NSRect(x: 0, y: 0, width: size, height: size).insetBy(dx: size * 0.09, dy: size * 0.09)
        NSColor(srgbRed: 0.035, green: 0.035, blue: 0.043, alpha: 1).setFill()
        NSBezierPath(roundedRect: tile, xRadius: tile.width * 0.23, yRadius: tile.width * 0.23).fill()
        let inner = tile.width * 0.78
        let move = NSAffineTransform()
        move.translateX(by: (size - inner) / 2, yBy: (size - inner) / 2)
        move.concat()
        NSColor(white: 0.98, alpha: 1).setFill()
        markPath(in: inner).fill()
        return true
    }
}
