// Draws the AIRoute icon (a drop of liquid glass over tide lines, a route running through it) into an .iconset.
import AppKit

let out = CommandLine.arguments[1]
try? FileManager.default.createDirectory(atPath: out, withIntermediateDirectories: true)

func color(_ h: UInt32, _ a: CGFloat = 1) -> CGColor {
    CGColor(srgbRed: CGFloat((h >> 16) & 255) / 255, green: CGFloat((h >> 8) & 255) / 255, blue: CGFloat(h & 255) / 255, alpha: a)
}
let space = CGColorSpace(name: CGColorSpace.sRGB)!
func gradient(_ c: [CGColor]) -> CGGradient { CGGradient(colorsSpace: space, colors: c as CFArray, locations: nil)! }

func draw(_ g: CGContext) {
    // 1024 canvas, standard macOS plate of 824 with rounded corners
    let plate = CGRect(x: 100, y: 100, width: 824, height: 824)
    let shape = CGPath(roundedRect: plate, cornerWidth: 186, cornerHeight: 186, transform: nil)
    g.saveGState()
    g.setShadow(offset: CGSize(width: 0, height: -12), blur: 28, color: color(0x000000, 0.35))
    g.addPath(shape); g.setFillColor(color(0x07141C)); g.fillPath()
    g.restoreGState()
    g.addPath(shape); g.clip()
    g.drawLinearGradient(gradient([color(0x1D7F93), color(0x0C3447), color(0x07141C)]), start: CGPoint(x: 200, y: 930), end: CGPoint(x: 800, y: 100), options: [])
    // tide contour lines
    for i in 0..<11 {
        let p = CGMutablePath()
        for x in stride(from: CGFloat(100), through: 930, by: 6) {
            let y = 130 + CGFloat(i) * 80 + sin(x / 110 + CGFloat(i) * 0.6) * 30
            if x == 100 { p.move(to: CGPoint(x: x, y: y)) } else { p.addLine(to: CGPoint(x: x, y: y)) }
        }
        g.addPath(p); g.setStrokeColor(color(0x8FEAF5, 0.16)); g.setLineWidth(5); g.strokePath()
    }
    // the drop
    let drop = CGMutablePath()
    drop.move(to: CGPoint(x: 512, y: 838))
    drop.addCurve(to: CGPoint(x: 752, y: 420), control1: CGPoint(x: 590, y: 700), control2: CGPoint(x: 752, y: 560))
    drop.addArc(center: CGPoint(x: 512, y: 420), radius: 240, startAngle: 0, endAngle: .pi, clockwise: true)
    drop.addCurve(to: CGPoint(x: 512, y: 838), control1: CGPoint(x: 272, y: 560), control2: CGPoint(x: 434, y: 700))
    g.saveGState()
    g.setShadow(offset: CGSize(width: 0, height: -26), blur: 60, color: color(0x000000, 0.55))
    g.addPath(drop); g.setFillColor(color(0x4FD1E8, 0.35)); g.fillPath()
    g.restoreGState()
    g.saveGState()
    g.addPath(drop); g.clip()
    g.drawLinearGradient(gradient([color(0xE9FCFF, 0.92), color(0x4FD1E8, 0.72), color(0x0E8AA8, 0.85)]), start: CGPoint(x: 370, y: 800), end: CGPoint(x: 660, y: 190), options: [])
    g.drawRadialGradient(gradient([color(0x4FE0A6, 0.9), color(0x4FE0A6, 0)]), startCenter: CGPoint(x: 610, y: 260), startRadius: 0, endCenter: CGPoint(x: 610, y: 260), endRadius: 260, options: [])
    g.restoreGState()
    g.addPath(drop); g.setStrokeColor(color(0xFFFFFF, 0.65)); g.setLineWidth(7); g.strokePath()
    // highlight
    let glint = CGMutablePath()
    glint.addArc(center: CGPoint(x: 512, y: 420), radius: 196, startAngle: .pi * 0.98, endAngle: .pi * 0.68, clockwise: true)
    g.addPath(glint); g.setStrokeColor(color(0xFFFFFF, 0.8)); g.setLineWidth(22); g.setLineCap(.round); g.strokePath()
    // the route: two stations joined by a current
    let route = CGMutablePath()
    route.move(to: CGPoint(x: 408, y: 338))
    route.addCurve(to: CGPoint(x: 616, y: 500), control1: CGPoint(x: 540, y: 320), control2: CGPoint(x: 484, y: 514))
    g.addPath(route); g.setStrokeColor(color(0x07141C, 0.9)); g.setLineWidth(38); g.strokePath()
    g.setFillColor(color(0x07141C))
    g.fillEllipse(in: CGRect(x: 364, y: 294, width: 88, height: 88))
    g.fillEllipse(in: CGRect(x: 572, y: 456, width: 88, height: 88))
    g.setFillColor(color(0xFFFFFF))
    g.fillEllipse(in: CGRect(x: 390, y: 320, width: 36, height: 36))
    g.fillEllipse(in: CGRect(x: 598, y: 482, width: 36, height: 36))
}

for (name, px) in [("16x16", 16), ("16x16@2x", 32), ("32x32", 32), ("32x32@2x", 64), ("128x128", 128), ("128x128@2x", 256), ("256x256", 256), ("256x256@2x", 512), ("512x512", 512), ("512x512@2x", 1024)] {
    let g = CGContext(data: nil, width: px, height: px, bitsPerComponent: 8, bytesPerRow: 0, space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    g.scaleBy(x: CGFloat(px) / 1024, y: CGFloat(px) / 1024)
    draw(g)
    let rep = NSBitmapImageRep(cgImage: g.makeImage()!)
    try rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: "\(out)/icon_\(name).png"))
}
