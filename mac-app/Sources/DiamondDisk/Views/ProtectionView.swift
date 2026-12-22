import SwiftUI

public struct ProtectionView: View {
    @ObservedObject var care: CareStore

    public var body: some View {
        ScrollView {
            VStack(spacing: 20) {
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Protection").font(.title2.weight(.bold))
                        Text("Quick check of the built-in security features protecting your Mac.").font(.callout).foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button {
                        care.loadProtection(force: true)
                    } label: {
                        Label("Refresh", systemImage: "arrow.clockwise")
                    }
                    .disabled(care.protectionBusy)
                }

                if let st = care.protection {
                    HStack(spacing: 28) {
                        scoreRing(score: Int(st.score))
                        VStack(alignment: .leading, spacing: 10) {
                            Text(st.provider).font(.title3.weight(.semibold))
                            statusRow("Built-in protection", on: st.enabled)
                            statusRow("Real-time checks", on: st.realtime)
                            statusRow("Firewall", on: st.firewall)
                            Text("DiamondDisk checks system posture only and does not replace built-in security.")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                        Spacer()
                    }
                    .padding(24)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16))

                    VStack(alignment: .leading, spacing: 8) {
                        Text("Details").font(.headline)
                        ForEach(st.notes, id: \.self) { note in
                            HStack(spacing: 8) {
                                Image(systemName: "checkmark.circle").foregroundStyle(Color.accentColor)
                                Text(note).font(.callout)
                            }
                        }
                    }
                    .padding(18)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 14))
                } else {
                    ProgressView("Checking system security…").padding(40)
                }
            }
            .padding(24)
        }
        .onAppear { care.loadProtection() }
    }

    private func scoreRing(score: Int) -> some View {
        let clamped = max(0, min(100, score))
        let color: Color = clamped >= 80 ? .green : clamped >= 50 ? .orange : .red
        return ZStack {
            Circle().stroke(Color.secondary.opacity(0.18), lineWidth: 12)
            Circle()
                .trim(from: 0, to: CGFloat(clamped) / 100.0)
                .stroke(color, style: StrokeStyle(lineWidth: 12, lineCap: .round))
                .rotationEffect(.degrees(-90))
            VStack(spacing: 0) {
                Text("\(clamped)").font(.system(size: 36, weight: .bold).monospacedDigit())
                Text("/ 100").font(.caption).foregroundStyle(.secondary)
            }
        }
        .frame(width: 140, height: 140)
    }

    private func statusRow(_ label: String, on: Bool?) -> some View {
        HStack(spacing: 8) {
            Text(label).font(.callout)
            Spacer()
            let (text, color): (String, Color) = on == true ? ("On", .green) : on == false ? ("Off", .red) : ("Unknown", .secondary)
            Text(text)
                .font(.caption.weight(.semibold))
                .padding(.horizontal, 8)
                .padding(.vertical, 2)
                .background(Capsule().fill(color.opacity(0.18)))
                .foregroundStyle(color)
        }
        .frame(maxWidth: 260)
    }
}
