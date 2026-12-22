import AppKit
import SwiftUI

public struct FeedbackView: View {
    @ObservedObject var care: CareStore

    @State private var kind = "idea"
    @State private var rating = 5
    @State private var message = ""
    @State private var email = ""
    @State private var includeSys = true
    @State private var statusText: String? = nil

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Text("Feedback").font(.title2.weight(.bold))
                Text("Saved locally on your Mac with zero tracking. Optionally open in your mail app.").font(.callout).foregroundStyle(.secondary)

                Picker("Type", selection: $kind) {
                    Text("Idea").tag("idea")
                    Text("Bug").tag("bug")
                    Text("Love").tag("love")
                }
                .pickerStyle(.segmented)
                .frame(maxWidth: 280)

                HStack {
                    Text("Rating:").font(.callout)
                    ForEach(1...5, id: \.self) { star in
                        Button {
                            rating = star
                        } label: {
                            Image(systemName: star <= rating ? "star.fill" : "star")
                                .foregroundStyle(star <= rating ? .orange : .secondary)
                        }
                        .buttonStyle(.plain)
                    }
                }

                TextEditor(text: $message)
                    .font(.body)
                    .frame(minHeight: 120)
                    .overlay(RoundedRectangle(cornerRadius: 8).stroke(Color.secondary.opacity(0.3)))

                TextField("Optional reply email", text: $email)
                    .textFieldStyle(.roundedBorder)
                    .frame(maxWidth: 320)

                Toggle("Include OS & architecture (home path and username are stripped)", isOn: $includeSys)

                HStack {
                    Button("Save Feedback") {
                        Task {
                            let res = await CareEngine.saveFeedback(
                                kind: kind,
                                rating: UInt8(rating),
                                message: message,
                                email: email,
                                includeSys: includeSys
                            )
                            statusText = res.message
                            care.toast(res.message, isError: !res.ok)
                            if res.ok {
                                message = ""
                            }
                        }
                    }
                    .buttonStyle(.borderedProminent)
                    if let statusText {
                        Text(statusText).font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
            .padding(24)
            .frame(maxWidth: 640, alignment: .leading)
        }
    }
}

public struct SupportView: View {
    private let projectURL = "https://github.com/imranhasanhira/diamond-disk"

    public var body: some View {
        VStack(spacing: 16) {
            Image(systemName: "heart.circle.fill")
                .font(.system(size: 56))
                .foregroundStyle(.pink)
            Text("Support DiamondDisk").font(.title.weight(.bold))
            Text("DiamondDisk is free, MIT-licensed, and 100% offline. No subscriptions, no telemetry, no ads.")
                .font(.callout)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 420)
            Button {
                if CareEngine.isAllowedExternalURL(projectURL), let url = URL(string: projectURL) {
                    NSWorkspace.shared.open(url)
                }
            } label: {
                Label("Open Project Page", systemImage: "safari")
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.large)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(24)
    }
}
