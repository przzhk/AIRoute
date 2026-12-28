import SwiftUI

/// "Tidepool": deep water in the dark, shallow lagoon in the light.
enum Palette {
    private static func ns(_ hex: UInt32) -> NSColor {
        NSColor(srgbRed: CGFloat((hex >> 16) & 255) / 255, green: CGFloat((hex >> 8) & 255) / 255, blue: CGFloat(hex & 255) / 255, alpha: 1)
    }
    static func dyn(_ light: UInt32, _ dark: UInt32) -> Color {
        Color(nsColor: NSColor(name: nil) { $0.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? ns(dark) : ns(light) })
    }
    static let bg = dyn(0xEAF3F6, 0x07141C)
    static let bg2 = dyn(0xD5E9F2, 0x0C2633)
    static let surface = dyn(0xFFFFFF, 0x102330)
    static let text = dyn(0x0B1F2A, 0xEAF6FA)
    static let text2 = dyn(0x456070, 0x9DB8C4)
    static let accent = dyn(0x006E8C, 0x4FD1E8)
    static let onAccent = dyn(0xFFFFFF, 0x03222B)
    static let good = dyn(0x08754F, 0x4FE0A6)
    static let warn = dyn(0x8A5300, 0xFFC467)
    static let danger = dyn(0xB4233C, 0xFF7D8E)
    static let frost = dyn(0x2F62B0, 0xA9CBFF)
    // backdrop only: saturated pools for the glass to bend
    static let lagoon = dyn(0x8FD8E4, 0x0E5466)
    static let kelp = dyn(0xB4E8CF, 0x0D4A45)
    static let dusk = dyn(0xC3D4F7, 0x1B2B5C)
}

enum Motion {
    static var reduced: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }
    static var spring: Animation? { reduced ? nil : .spring(response: 0.45, dampingFraction: 0.82) }
}

/// Glass for the control layer, with a solid fallback for Reduce Transparency.
struct TideGlass<S: Shape>: ViewModifier {
    @Environment(\.accessibilityReduceTransparency) private var solid
    var shape: S
    var tint: Color?
    var interactive: Bool
    func body(content: Content) -> some View {
        if solid {
            content.background(shape.fill(Palette.surface)).overlay(shape.stroke((tint ?? Palette.text2).opacity(0.5), lineWidth: 1))
        } else {
            content.glassEffect(Glass.regular.tint(tint).interactive(interactive), in: shape)
        }
    }
}

struct Prominent: ViewModifier {
    @Environment(\.isEnabled) private var enabled
    func body(content: Content) -> some View {
        content.buttonStyle(.glassProminent).tint(Palette.accent).foregroundStyle(enabled ? Palette.onAccent : Palette.text)
    }
}

/// Keeps the label readable when the window is not key: the system otherwise fades it until it reads as disabled.
struct Quiet: ViewModifier {
    @Environment(\.isEnabled) private var enabled
    func body(content: Content) -> some View {
        content.buttonStyle(.glass).tint(nil as Color?).foregroundStyle(enabled ? Palette.text : Palette.text2)
    }
}

/// Content cards: a quiet translucent surface, deliberately not glass.
struct Card: ViewModifier {
    @Environment(\.accessibilityReduceTransparency) private var solid
    @Environment(\.colorScheme) private var scheme
    var padding: CGFloat
    var tint: Color?
    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: 20, style: .continuous)
        content.padding(padding)
            .background {
                shape.fill(Palette.surface.opacity(solid ? 1 : scheme == .dark ? 0.66 : 0.72))
                if let tint { shape.fill(tint.opacity(0.10)) }
            }
            .overlay(shape.strokeBorder(.white.opacity(scheme == .dark ? 0.08 : 0.6), lineWidth: 1))
            .shadow(color: .black.opacity(scheme == .dark ? 0.25 : 0.06), radius: 14, y: 6)
    }
}

extension View {
    func tideGlass<S: Shape>(_ shape: S, tint: Color? = nil, interactive: Bool = false) -> some View {
        modifier(TideGlass(shape: shape, tint: tint, interactive: interactive))
    }
    /// The primary glass button; dark-mode accent is light, so the label takes the palette's "on" colour.
    func prominent() -> some View { modifier(Prominent()) }
    /// A plain glass button: the window's accent tint must not fill it like a primary one.
    func quiet() -> some View { modifier(Quiet()) }
    func card(_ padding: CGFloat = 18, tint: Color? = nil) -> some View { modifier(Card(padding: padding, tint: tint)) }
}

/// The backdrop: slow mesh of water colours, tinted by the link state, with depth contour lines.
struct TideBackground: View {
    var tone: Tone
    @Environment(\.accessibilityReduceMotion) private var still
    @Environment(\.accessibilityReduceTransparency) private var solid
    @Environment(\.controlActiveState) private var active
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        if solid {
            LinearGradient(colors: [Palette.bg, Palette.bg2], startPoint: .top, endPoint: .bottom)
        } else {
            TimelineView(.animation(minimumInterval: 1 / 20, paused: still || active == .inactive)) { ctx in
                let t = still ? 0 : ctx.date.timeIntervalSinceReferenceDate
                let a = Float(sin(t / 7)) * 0.12, b = Float(cos(t / 9)) * 0.12
                ZStack {
                    MeshGradient(width: 3, height: 3, points: [
                        [0, 0], [0.5 + a, 0], [1, 0],
                        [0, 0.5 - b], [0.55 + b, 0.45 + a], [1, 0.5 + a],
                        [0, 1], [0.45 - a, 1], [1, 1],
                    ], colors: [
                        Palette.bg, Palette.bg2, tint.opacity(0.55).mix(with: Palette.bg, by: 0.45),
                        Palette.kelp.mix(with: Palette.bg, by: 0.35), Palette.lagoon.mix(with: Palette.bg, by: 0.25), Palette.bg2,
                        Palette.bg, Palette.dusk.mix(with: Palette.bg, by: 0.2), Palette.bg,
                    ])
                    contours(t)
                }
            }
        }
    }

    private var tint: Color { tone == .idle ? Palette.dusk : tone.color }

    private func contours(_ t: Double) -> some View {
        Canvas { g, size in
            let ink = scheme == .dark ? Color.white : Palette.accent
            for i in 0..<14 {
                var p = Path()
                let base = size.height * CGFloat(i) / 12
                for x in stride(from: CGFloat(0), through: size.width + 12, by: 12) {
                    let u = Double(x)
                    let y = base + CGFloat(sin(u / 140 + t / 5 + Double(i) * 0.55) * 22 + sin(u / 57 - t / 8 + Double(i)) * 7)
                    if x == 0 { p.move(to: CGPoint(x: x, y: y)) } else { p.addLine(to: CGPoint(x: x, y: y)) }
                }
                g.stroke(p, with: .color(ink.opacity(i % 3 == 0 ? 0.13 : 0.06)), lineWidth: i % 3 == 0 ? 1.4 : 1)
            }
        }
    }
}

struct Pill: View {
    var text: String
    var tone: Tone
    var body: some View {
        Text(text).font(.caption.weight(.semibold)).foregroundStyle(tone.color)
            .padding(.horizontal, 9).padding(.vertical, 3)
            .background(tone.color.opacity(0.14), in: Capsule())
    }
}

struct SectionTitle: View {
    var text: String
    init(_ text: String) { self.text = text }
    var body: some View {
        Text(text).font(.system(.headline, design: .rounded)).foregroundStyle(Palette.text)
            .accessibilityAddTraits(.isHeader)
    }
}

struct ToastStack: View {
    var store: Store
    var body: some View {
        VStack(spacing: 8) {
            ForEach(store.toasts) { t in
                Label(t.text, systemImage: t.bad ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
                    .foregroundStyle(t.bad ? Palette.danger : Palette.text)
                    .padding(.horizontal, 16).padding(.vertical, 10)
                    .tideGlass(Capsule())
                    .onTapGesture { store.toasts.removeAll { $0.id == t.id } }
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .padding(.bottom, 18)
    }
}

/// Every screen: title row plus scrolling content of bounded width.
struct Page<Content: View, Actions: View>: View {
    var title: String
    @ViewBuilder var actions: () -> Actions
    @ViewBuilder var content: () -> Content
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                HStack(alignment: .center) {
                    Text(title).font(.system(size: 30, weight: .bold, design: .rounded)).foregroundStyle(Palette.text)
                    Spacer()
                    actions()
                }
                content()
            }
            .frame(maxWidth: 820)
            .padding(.horizontal, 28).padding(.top, 8).padding(.bottom, 32)
            .frame(maxWidth: .infinity)
        }
        .scrollIndicators(.automatic)
    }
}
