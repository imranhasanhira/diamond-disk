import SwiftUI
import AppKit

/// On-demand `lstat` metadata fetched off the main thread for File Inspector (`Cmd+I`).
public struct FileStatDetail {
    public var logicalBytes: UInt64 = 0
    public var inode: UInt64 = 0
    public var linkCount: UInt32 = 1
    public var created: Date?
    public var modified: Date?
    public var modeString: String = "----------"
    public var ownerString: String = "—"

    public static func fetch(path: String) -> FileStatDetail {
        var st = stat()
        guard lstat(path, &st) == 0 else { return FileStatDetail() }
        var detail = FileStatDetail()
        detail.logicalBytes = UInt64(max(0, st.st_size))
        detail.inode = st.st_ino
        detail.linkCount = UInt32(st.st_nlink)
        detail.modified = Date(timeIntervalSince1970: TimeInterval(st.st_mtimespec.tv_sec))
        detail.created = Date(timeIntervalSince1970: TimeInterval(st.st_birthtimespec.tv_sec))
        detail.modeString = formatMode(st.st_mode)
        let user = getpwuid(st.st_uid).flatMap { String(cString: $0.pointee.pw_name) } ?? "\(st.st_uid)"
        let group = getgrgid(st.st_gid).flatMap { String(cString: $0.pointee.gr_name) } ?? "\(st.st_gid)"
        detail.ownerString = "\(user):\(group)"
        return detail
    }

    private static func formatMode(_ mode: mode_t) -> String {
        let typeChar: Character
        switch mode & S_IFMT {
        case S_IFDIR: typeChar = "d"
        case S_IFLNK: typeChar = "l"
        default: typeChar = "-"
        }
        let bits: [(mode_t, Character)] = [
            (S_IRUSR, "r"), (S_IWUSR, "w"), (S_IXUSR, "x"),
            (S_IRGRP, "r"), (S_IWGRP, "w"), (S_IXGRP, "x"),
            (S_IROTH, "r"), (S_IWOTH, "w"), (S_IXOTH, "x"),
        ]
        var s = String(typeChar)
        for (mask, ch) in bits {
            s.append((mode & mask) != 0 ? ch : "-")
        }
        return s
    }
}

/// Screen 7: File Inspector popover (`Cmd+I`).
public struct FileInspectorPopover: View {
    public let item: ScanNodeItem
    public let fullPath: String
    public let summary: ScanNodeSummary?
    public let formatBytes: (UInt64) -> String
    public let onAddToCollector: () -> Void
    public let onDone: () -> Void

    @State private var statDetail = FileStatDetail()

    public var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(item.name)
                    .font(.headline)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Spacer()
                Button("Done", action: onDone)
                    .controlSize(.small)
            }
            Divider()
            Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 6) {
                row("Path:", fullPath)
                row("Allocated:", "\(formatBytes(summary?.allocatedBytes ?? item.sizeBytes)) (Logical: \(formatBytes(statDetail.logicalBytes)))")
                row("Items:", "\(summary?.itemCount ?? 1)")
                row("Inode:", "\(statDetail.inode) (Links: \(statDetail.linkCount))")
                row("Created:", formatDate(statDetail.created))
                row("Modified:", formatDate(statDetail.modified))
                row("Mode:", "\(statDetail.modeString) (\(statDetail.ownerString))")
                row("Flags:", flagsLabel)
            }
            .font(.caption)
            Divider()
            HStack {
                Button("Reveal in Finder") {
                    NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: fullPath)])
                }
                Spacer()
                Button("Add to Collector", action: onAddToCollector)
                    .disabled(item.isVirtual)
            }
        }
        .padding(16)
        .frame(width: 390)
        .task(id: fullPath) {
            let p = fullPath
            let fetched = await Task.detached(priority: .userInitiated) {
                FileStatDetail.fetch(path: p)
            }.value
            self.statDetail = fetched
        }
    }

    private func row(_ label: String, _ value: String) -> some View {
        GridRow {
            Text(label).foregroundStyle(.secondary)
            Text(value).lineLimit(2).truncationMode(.middle).textSelection(.enabled)
        }
    }

    private var flagsLabel: String {
        var tags: [String] = []
        if item.isDir { tags.append("Directory") }
        if item.isPackage { tags.append("Package") }
        if item.isHidden { tags.append("Hidden") }
        if item.isSymlink { tags.append("Symlink") }
        if item.isSIP { tags.append("SIP") }
        if item.isPermDenied { tags.append("Denied") }
        if item.isVirtual { tags.append("Virtual") }
        return tags.isEmpty ? "Standard" : tags.joined(separator: ", ")
    }

    private func formatDate(_ date: Date?) -> String {
        guard let date else { return "—" }
        let df = DateFormatter()
        df.dateFormat = "yyyy-MM-dd HH:mm"
        return df.string(from: date)
    }
}
