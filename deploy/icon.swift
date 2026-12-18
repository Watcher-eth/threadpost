// Render the website vector directly into a macOS icon set at packaging time.
import AppKit

let output = URL(fileURLWithPath: CommandLine.arguments[1])
let svg = try String(contentsOfFile: "docs/mark.svg", encoding: .utf8)
let white = svg.replacingOccurrences(of: "#2243f3", with: "#ffffff")
guard let mark = NSImage(data: Data(white.utf8)) else { fatalError("Missing Collab vector") }
try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
for size in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let n = size * scale
        let image = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: n, pixelsHigh: n, bitsPerSample: 8,
            samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        NSGraphicsContext.saveGraphicsState()
        let ctx = NSGraphicsContext(bitmapImageRep: image)!
        NSGraphicsContext.current = ctx
        ctx.cgContext.scaleBy(x: CGFloat(n)/1024, y: CGFloat(n)/1024)
        let rect = NSRect(x: 100, y: 100, width: 824, height: 824)
        let tile = NSBezierPath(roundedRect: rect, xRadius: 188, yRadius: 188)
        NSGraphicsContext.saveGraphicsState()
        let shadow = NSShadow()
        shadow.shadowOffset = NSSize(width: 0, height: -CGFloat(n)*0.011)
        shadow.shadowBlurRadius = CGFloat(n)*0.022
        shadow.shadowColor = NSColor.black.withAlphaComponent(0.26)
        shadow.set()
        NSColor.blue.setFill()
        tile.fill()
        NSGraphicsContext.restoreGraphicsState()
        NSGradient(colors: [
            NSColor(srgbRed: 0.32, green: 0.48, blue: 1, alpha: 1),
            NSColor(srgbRed: 0.13, green: 0.26, blue: 0.96, alpha: 1),
            NSColor(srgbRed: 0.075, green: 0.15, blue: 0.80, alpha: 1)
        ])!.draw(in: tile, angle: -85)
        mark.draw(in: NSRect(x: 227, y: 248, width: 528, height: 528))
        NSGraphicsContext.restoreGraphicsState()
        let suffix = scale == 2 ? "@2x" : ""
        try image.representation(using: .png, properties: [:])!.write(to:
            output.appendingPathComponent("icon_\(size)x\(size)\(suffix).png"))
    }
}
