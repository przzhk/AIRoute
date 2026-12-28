import SwiftUI

/// Apps -> power orb -> exit country, joined by currents that flow while traffic goes through the proxy.
struct RouteStage: View {
    var store: Store
    var state: CoreState
    @Environment(\.accessibilityReduceMotion) private var still
    @Environment(\.controlActiveState) private var active

    private var tone: Tone { Words.tone(state) }

    var body: some View {
        GeometryReader { geo in
            let w = geo.size.width, h = geo.size.height
            let side: CGFloat = min(200, w * 0.28)
            let orb = CGPoint(x: w / 2, y: h / 2)
            let n = CGFloat(state.apps.count)
            let appY = { (i: Int) in h / 2 + (CGFloat(i) - (n - 1) / 2) * 58 }
            ZStack {
                currents(from: (0..<state.apps.count).map { CGPoint(x: side, y: appY($0)) }, orb: orb, exit: CGPoint(x: w - side, y: h / 2))
                GlassEffectContainer(spacing: 6) {
                    ZStack {
                        ForEach(Array(state.apps.enumerated()), id: \.element.id) { i, app in
                            station(app).frame(width: side).position(x: side / 2, y: appY(i))
                        }
                        powerOrb.position(orb)
                        exit.frame(width: side).position(x: w - side / 2, y: h / 2)
                    }
                }
            }
        }
        .frame(height: max(236, CGFloat(state.apps.count) * 58 + 8))
    }

    private func currents(from apps: [CGPoint], orb: CGPoint, exit: CGPoint) -> some View {
        let flowing = state.link.phase == .online && state.on
        let waiting = [.starting, .checking].contains(state.link.phase)
        return TimelineView(.animation(minimumInterval: 1 / 30, paused: still || active == .inactive || !(flowing || waiting))) { ctx in
            Canvas { g, _ in
                let t = ctx.date.timeIntervalSinceReferenceDate
                let color = state.link.phase == .off ? Palette.text2 : tone.color
                func curve(_ a: CGPoint, _ b: CGPoint) -> Path {
                    var p = Path()
                    p.move(to: a)
                    let mid = (a.x + b.x) / 2
                    p.addCurve(to: b, control1: CGPoint(x: mid, y: a.y), control2: CGPoint(x: mid, y: b.y))
                    return p
                }
                let style = StrokeStyle(lineWidth: 2, lineCap: .round, dash: flowing || waiting ? [] : [2, 7])
                let dots = StrokeStyle(lineWidth: 5, lineCap: .round, dash: [0.1, 26], dashPhase: CGFloat(-t * 34).truncatingRemainder(dividingBy: 26.1))
                for p in apps.map({ curve($0, orb) }) + [curve(orb, exit)] {
                    g.stroke(p, with: .color(color.opacity(flowing ? 0.45 : 0.4)), style: style)
                    if flowing || waiting { g.stroke(p, with: .color(color), style: dots) }
                }
            }
        }
        .accessibilityHidden(true)
    }

    private func station(_ app: AppView) -> some View {
        let here = store.installed[app.id] ?? true
        let (t, label) = Words.app(app, state, installed: here)
        return Button { store.screen = .apps } label: {
            HStack(spacing: 10) {
                AppMark(id: app.id, icon: store.icons[app.id], size: 28)
                VStack(alignment: .leading, spacing: 0) {
                    Text(app.name).font(.callout.weight(.semibold)).foregroundStyle(Palette.text).lineLimit(1)
                    Text(label).font(.caption).foregroundStyle(t.color).lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 10).frame(height: 46)
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .tideGlass(Capsule(), tint: t == .frost ? Palette.frost.opacity(0.35) : nil, interactive: true)
    }

    private var powerOrb: some View {
        Button { store.togglePower() } label: {
            VStack(spacing: 8) {
                Image(systemName: state.guardState.frozen.isEmpty ? "power" : "snowflake")
                    .font(.system(size: 46, weight: .medium))
                    .contentTransition(.symbolEffect(.replace))
                Text(state.on ? "Выключить" : "Включить").font(.system(.callout, design: .rounded).weight(.semibold))
            }
            .foregroundStyle(state.on ? tone.color : Palette.text)
            .frame(width: 156, height: 156)
            .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .tideGlass(Circle(), tint: state.on ? tone.color.opacity(0.22) : nil, interactive: true)
        .background {
            // ripples around the orb
            ForEach(1..<4) { i in
                Circle().stroke(tone.color.opacity(state.on ? 0.32 / Double(i) : 0.08), lineWidth: 1.5).padding(CGFloat(-13 * i))
            }
        }
        .accessibilityLabel(state.on ? "Выключить AIRoute" : "Включить AIRoute")
        .accessibilityValue(Words.stateWord(state))
    }

    private var exit: some View {
        let through = state.link.phase == .online || state.link.phase == .checking || (state.link.phase == .blocked && !state.guardState.protect)
        let title: String = switch state.link.phase {
        case .reconnecting: "Не отвечает"
        case .offline: "Нет интернета"
        case .off: "Напрямую"
        default: state.country.isEmpty ? "Прокси" : Words.country(state.country)
        }
        let sub = state.link.phase == .off ? "ваш настоящий адрес" : through ? "Через прокси" : state.link.phase == .starting ? "Ждёт проверки" : "Закрыты"
        return Button { store.screen = .proxies } label: {
            VStack(spacing: 5) {
                if state.link.phase != .off && !state.country.isEmpty {
                    Text(Words.flag(state.country)).font(.system(size: 34)).accessibilityHidden(true)
                } else {
                    Image(systemName: "globe").font(.system(size: 30, weight: .light)).foregroundStyle(Palette.text2)
                }
                Text(title).font(.system(.title3, design: .rounded).weight(.semibold)).foregroundStyle(Palette.text)
                    .lineLimit(1).minimumScaleFactor(0.7)
                Text(sub).font(.caption).foregroundStyle(tone == .idle ? Palette.text2 : tone.color)
                if through && !state.ip.isEmpty {
                    Text(state.ip).font(.caption.monospaced()).foregroundStyle(Palette.text2).help("Адрес, который видят сайты")
                }
            }
            .padding(14).frame(maxWidth: .infinity)
            .contentShape(RoundedRectangle(cornerRadius: 26))
        }
        .buttonStyle(.plain)
        .tideGlass(RoundedRectangle(cornerRadius: 26, style: .continuous), interactive: true)
    }
}

/// App icon from the backend, or a monogram of our own.
struct AppMark: View {
    var id: String
    var icon: NSImage?
    var size: CGFloat
    var body: some View {
        if let icon {
            Image(nsImage: icon).resizable().frame(width: size, height: size)
        } else {
            let (letter, a, b): (String, UInt32, UInt32) = switch id {
            case "claude", "claudeCode": ("C", 0xC8643F, 0xE79A6B)
            case "chatgpt", "openai", "codexCli": ("G", 0x0E7C66, 0x3BB795)
            case "antigravity": ("A", 0x3E62C9, 0x6FA8F5)
            default: ("X", 0x3B3F55, 0x6C7191)
            }
            Text(letter).font(.system(size: size * 0.5, weight: .bold, design: .rounded)).foregroundStyle(.white)
                .frame(width: size, height: size)
                .background(LinearGradient(colors: [rgb(a), rgb(b)], startPoint: .bottomLeading, endPoint: .topTrailing), in: RoundedRectangle(cornerRadius: size * 0.28, style: .continuous))
                .accessibilityHidden(true)
        }
    }
    private func rgb(_ h: UInt32) -> Color { Color(red: Double((h >> 16) & 255) / 255, green: Double((h >> 8) & 255) / 255, blue: Double(h & 255) / 255) }
}
