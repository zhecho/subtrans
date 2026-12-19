// Makes a Chrome Web Store screenshot (1280 × 800 and 640 × 400 PNG) from any screenshot:
//
//   swift tools/store-screenshot/compose.swift <in> <out-prefix> --crop x,y,w,h [--mask x,y,w,h]...
//
// Coordinates are pixels of the input, origin top left. The crop is scaled to fit and centred on
// black; each mask is painted black first (hide what should not be public, such as a profile
// picture). Writes <out-prefix>-1280x800.png and <out-prefix>-640x400.png.
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

func rect(_ s: String) -> CGRect {
    let n = s.split(separator: ",").compactMap { Double($0) }
    guard n.count == 4 else { fatalError("expected x,y,w,h, got \(s)") }
    return CGRect(x: n[0], y: n[1], width: n[2], height: n[3])
}

var args = Array(CommandLine.arguments.dropFirst())
guard args.count >= 2 else { fatalError("usage: compose.swift <in> <out-prefix> --crop x,y,w,h [--mask x,y,w,h]...") }
let (input, prefix) = (args.removeFirst(), args.removeFirst())
var crop: CGRect?
var masks: [CGRect] = []
while !args.isEmpty {
    let flag = args.removeFirst()
    guard !args.isEmpty else { fatalError("\(flag) needs x,y,w,h") }
    switch flag {
    case "--crop": crop = rect(args.removeFirst())
    case "--mask": masks.append(rect(args.removeFirst()))
    default: fatalError("unknown option \(flag)")
    }
}

guard let src = CGImageSourceCreateWithURL(URL(fileURLWithPath: input) as CFURL, nil),
      let image = CGImageSourceCreateImageAtIndex(src, 0, nil)
else { fatalError("cannot read \(input)") }
let (iw, ih) = (CGFloat(image.width), CGFloat(image.height))
let area = crop ?? CGRect(x: 0, y: 0, width: iw, height: ih)

for (w, h) in [(1280, 800), (640, 400)] {
    let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0,
                        space: CGColorSpace(name: CGColorSpace.sRGB)!,
                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.interpolationQuality = .high
    ctx.setFillColor(CGColor(red: 0, green: 0, blue: 0, alpha: 1))
    ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
    let scale = min(CGFloat(w) / area.width, CGFloat(h) / area.height)
    let (dw, dh) = (area.width * scale, area.height * scale)
    let (ox, oy) = ((CGFloat(w) - dw) / 2, (CGFloat(h) - dh) / 2)
    // Input pixels (top-left origin) → output points (bottom-left origin).
    let place = { (r: CGRect) in
        CGRect(x: ox + (r.minX - area.minX) * scale, y: oy + dh - (r.maxY - area.minY) * scale,
               width: r.width * scale, height: r.height * scale)
    }
    ctx.saveGState()
    ctx.clip(to: CGRect(x: ox, y: oy, width: dw, height: dh))
    ctx.draw(image, in: place(CGRect(x: 0, y: 0, width: iw, height: ih)))
    ctx.restoreGState()
    for m in masks { ctx.fill(place(m)) }

    let out = URL(fileURLWithPath: "\(prefix)-\(w)x\(h).png")
    try? FileManager.default.createDirectory(at: out.deletingLastPathComponent(), withIntermediateDirectories: true)
    guard let dest = CGImageDestinationCreateWithURL(out as CFURL, UTType.png.identifier as CFString, 1, nil)
    else { fatalError("cannot write \(out.path)") }
    CGImageDestinationAddImage(dest, ctx.makeImage()!, nil)
    guard CGImageDestinationFinalize(dest) else { fatalError("cannot write \(out.path)") }
    print(out.path)
}
