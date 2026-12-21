import AppKit
import SwiftUI

/// Always-visible 32 pt tab strip: pinned **Home** tab, scrollable scan tabs with `+` right after the last tab, and Preferences at the right end.
public struct WorkspaceTabBar: View {
    @ObservedObject var manager: WorkspaceTabManager

    public static let height: CGFloat = 32

    public var body: some View {
        HStack(spacing: 0) {
            ForEach(manager.tabs.filter { !$0.isClosable }) { tab in
                tabItem(tab)
            }
            Divider().frame(height: 16)
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 2) {
                    ForEach(manager.tabs.filter { $0.isClosable }) { tab in
                        tabItem(tab)
                    }
                    Button {
                        manager.switchToHome()
                    } label: {
                        Image(systemName: "plus")
                            .frame(width: 26, height: 26)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .help("New Scan (Home) — Cmd+T")
                    .accessibilityLabel("New Scan")
                }
                .padding(.horizontal, 4)
            }
            Spacer(minLength: 0)
            Divider().frame(height: 16)
            Button {
                NSApp.sendAction(Selector(("showSettingsWindow:")), to: nil, from: nil)
            } label: {
                Image(systemName: "gearshape")
                    .frame(width: 30, height: Self.height)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help("Preferences (Cmd+,)")
            .accessibilityLabel("Preferences")
        }
        .frame(height: Self.height)
        .background(.bar)
        .overlay(alignment: .bottom) { Divider() }
    }

    @ViewBuilder
    private func tabItem(_ tab: WorkspaceTab) -> some View {
        switch tab.kind {
        case .home:
            TabChip(title: tab.title, icon: tab.icon, isSelected: manager.selectedTabId == tab.id, isClosable: false, session: nil) {
                manager.select(tab.id)
            } onClose: {}
        case .scan(let scan):
            TabChip(title: tab.title, icon: tab.icon, isSelected: manager.selectedTabId == tab.id, isClosable: true, session: scan.session) {
                manager.select(tab.id)
            } onClose: {
                manager.closeTab(id: tab.id)
            }
        }
    }
}

private struct TabChip: View {
    let title: String
    let icon: String
    let isSelected: Bool
    let isClosable: Bool
    let session: ScanSession?
    let onSelect: () -> Void
    let onClose: () -> Void

    @State private var hovering = false

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: icon)
                .font(.system(size: 11))
                .foregroundStyle(isSelected ? Color.accentColor : .secondary)
            Text(title)
                .font(.callout.weight(isSelected ? .semibold : .regular))
                .lineLimit(1)
                .truncationMode(.middle)
                .frame(maxWidth: 150)
            if let session {
                TabProgressRing(session: session)
            }
            if isClosable {
                Button(action: onClose) {
                    Image(systemName: "xmark")
                        .font(.system(size: 9, weight: .bold))
                        .frame(width: 16, height: 16)
                        .background(Circle().fill(hovering ? Color.secondary.opacity(0.25) : Color.clear))
                }
                .buttonStyle(.plain)
                .help("Close Tab (Cmd+W)")
                .accessibilityLabel("Close \(title)")
            }
        }
        .padding(.horizontal, 10)
        .frame(height: 26)
        .background(
            RoundedRectangle(cornerRadius: 6)
                .fill(isSelected ? Color.accentColor.opacity(0.16) : (hovering ? Color.secondary.opacity(0.12) : Color.clear))
        )
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture(perform: onSelect)
    }
}

private struct TabProgressRing: View {
    @ObservedObject var session: ScanSession

    var body: some View {
        if session.progress.state == .running || session.progress.state == .merging {
            let total = session.progress.totalVolumeUsedBytes
            if total > 0 {
                let pct = min(0.99, Double(session.progress.bytesScanned) / Double(total))
                ZStack {
                    Circle().stroke(Color.secondary.opacity(0.25), lineWidth: 2)
                    Circle().trim(from: 0, to: max(0.03, pct))
                        .stroke(Color.accentColor, style: StrokeStyle(lineWidth: 2, lineCap: .round))
                        .rotationEffect(.degrees(-90))
                }
                .frame(width: 12, height: 12)
            } else {
                ProgressView().controlSize(.mini).scaleEffect(0.6).frame(width: 12, height: 12)
            }
        }
    }
}
