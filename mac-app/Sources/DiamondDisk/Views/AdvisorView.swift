import SwiftUI

public struct AdvisorView: View {
    @ObservedObject var care: CareStore
    public var onNavigate: (SidebarSection) -> Void

    @State private var question = ""
    @State private var advice: LocalAdviceDTO? = nil

    private let prompts = [
        "What can I safely delete?",
        "Where are my biggest files?",
        "How about duplicate files?",
        "Developer caches",
    ]

    public var body: some View {
        VStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 10) {
                Text("Offline Smart Advisor").font(.title2.weight(.bold))
                Text("Instant local recommendations based on your scan results — 100% offline, zero network.").font(.callout).foregroundStyle(.secondary)
                HStack(spacing: 8) {
                    TextField("Ask about your disk space…", text: $question)
                        .textFieldStyle(.roundedBorder)
                        .onSubmit { ask() }
                    Button("Ask") { ask() }
                        .buttonStyle(.borderedProminent)
                }
                HStack(spacing: 8) {
                    ForEach(prompts, id: \.self) { p in
                        Button(p) {
                            question = p
                            ask()
                        }
                        .controlSize(.small)
                    }
                }
            }
            .padding(18)

            Divider()

            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if let adv = advice {
                        Text(adv.answer)
                            .font(.body)
                            .padding(16)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))

                        ForEach(adv.suggestions) { s in
                            let color: Color = s.verdict == "safe" ? .green : s.verdict == "keep" ? .red : .orange
                            HStack(spacing: 12) {
                                Text(s.verdict.uppercased())
                                    .font(.caption2.weight(.bold))
                                    .padding(.horizontal, 7)
                                    .padding(.vertical, 3)
                                    .background(Capsule().fill(color.opacity(0.18)))
                                    .foregroundStyle(color)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(s.path).font(.caption.monospaced()).lineLimit(1).truncationMode(.middle)
                                    Text(s.reason).font(.callout).foregroundStyle(.secondary)
                                }
                                Spacer()
                                if s.actionHint == "cleanup" {
                                    Button("Open Cleanup") { onNavigate(.cleanup) }.controlSize(.small)
                                } else if s.actionHint == "large-files" {
                                    Button("View") { onNavigate(.largeFiles) }.controlSize(.small)
                                } else if s.actionHint == "duplicates" {
                                    Button("View") { onNavigate(.duplicates) }.controlSize(.small)
                                }
                            }
                            .padding(12)
                            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 10))
                        }
                    } else {
                        Text("Pick a prompt above or type a question to inspect what is safe to clear.")
                            .foregroundStyle(.secondary)
                            .padding(24)
                    }
                }
                .padding(18)
            }
        }
        .onAppear {
            if advice == nil { ask("What can I safely delete?") }
        }
    }

    private func ask(_ preset: String? = nil) {
        let q = preset ?? question
        Task {
            advice = await CareEngine.localAdvice(question: q)
        }
    }
}
