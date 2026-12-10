import AppKit
// BookShelf icon: orange gradient, white open book, red ribbon. Book drawn in a 100x100 unit grid.
let size = 1024
let k = CGFloat(size) / 100
let cs = CGColorSpaceCreateDeviceRGB()
let ctx = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0, space: cs, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
let colors = [CGColor(red: 1.0, green: 0.66, blue: 0.24, alpha: 1), CGColor(red: 0.96, green: 0.40, blue: 0.07, alpha: 1)] as CFArray
let gradient = CGGradient(colorsSpace: cs, colors: colors, locations: [0, 1])!
ctx.drawLinearGradient(gradient, start: CGPoint(x: 0, y: CGFloat(size)), end: CGPoint(x: 0, y: 0), options: [])
// Flip to top-left origin.
ctx.translateBy(x: 0, y: CGFloat(size)); ctx.scaleBy(x: k, y: -k)
ctx.translateBy(x: 0, y: -4)
func page(_ left: Bool) -> CGPath {
  let p = CGMutablePath()
  let s: CGFloat = left ? -1 : 1
  let c: CGFloat = 50 + s * 1.4
  p.move(to: CGPoint(x: c, y: 33))
  p.addCurve(to: CGPoint(x: 50 + s * 32, y: 27), control1: CGPoint(x: 50 + s * 9, y: 26.5), control2: CGPoint(x: 50 + s * 20, y: 24.5))
  p.addLine(to: CGPoint(x: 50 + s * 32, y: 73))
  p.addCurve(to: CGPoint(x: c, y: 79), control1: CGPoint(x: 50 + s * 20, y: 70.5), control2: CGPoint(x: 50 + s * 9, y: 72.5))
  p.closeSubpath()
  return p
}
ctx.saveGState()
ctx.setShadow(offset: CGSize(width: 0, height: 1.2), blur: 3, color: CGColor(gray: 0, alpha: 0.18))
ctx.setFillColor(CGColor(gray: 1, alpha: 1))
ctx.addPath(page(true)); ctx.addPath(page(false)); ctx.fillPath()
ctx.restoreGState()
let ribbon = CGMutablePath()
ribbon.move(to: CGPoint(x: 66, y: 71)); ribbon.addLine(to: CGPoint(x: 66, y: 85)); ribbon.addLine(to: CGPoint(x: 69, y: 82))
ribbon.addLine(to: CGPoint(x: 72, y: 85)); ribbon.addLine(to: CGPoint(x: 72, y: 70.6)); ribbon.closeSubpath()
ctx.setFillColor(CGColor(red: 0.78, green: 0.16, blue: 0.10, alpha: 1)); ctx.addPath(ribbon); ctx.fillPath()
let rep = NSBitmapImageRep(cgImage: ctx.makeImage()!)
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
