import Foundation
import AppKit
import Quartz

/// Native macOS QuickLook (`QLPreviewPanel`) controller.
@MainActor
public final class QuickLookController: NSObject, QLPreviewPanelDataSource, QLPreviewPanelDelegate {
    public static let shared = QuickLookController()
    private var currentURL: URL?

    public func preview(url: URL?) {
        currentURL = url
        guard let panel = QLPreviewPanel.shared() else { return }
        if panel.isVisible && url == nil {
            panel.orderOut(nil)
            return
        }
        panel.dataSource = self
        panel.delegate = self
        panel.reloadData()
        if url != nil && !panel.isVisible {
            panel.makeKeyAndOrderFront(nil)
        }
    }

    public func toggle(url: URL?) {
        guard let panel = QLPreviewPanel.shared() else { return }
        if panel.isVisible {
            panel.orderOut(nil)
        } else if url != nil {
            preview(url: url)
        }
    }

    nonisolated public func numberOfPreviewItems(in panel: QLPreviewPanel!) -> Int {
        MainActor.assumeIsolated { currentURL == nil ? 0 : 1 }
    }

    nonisolated public func previewPanel(_ panel: QLPreviewPanel!, previewItemAt index: Int) -> QLPreviewItem! {
        MainActor.assumeIsolated { currentURL as QLPreviewItem? }
    }
}
