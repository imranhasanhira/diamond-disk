import SwiftUI

public struct ToastOverlayView: View {
    @ObservedObject var care: CareStore

    public var body: some View {
        VStack(alignment: .trailing, spacing: 8) {
            ForEach(care.toasts) { toast in
                HStack(spacing: 8) {
                    Image(systemName: toast.isError ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
                        .foregroundStyle(toast.isError ? .orange : .green)
                    Text(toast.text)
                        .font(.callout)
                        .lineLimit(2)
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 10))
                .shadow(color: .black.opacity(0.15), radius: 8, y: 3)
                .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .padding(16)
        .allowsHitTesting(false)
    }
}
