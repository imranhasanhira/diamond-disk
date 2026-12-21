import Foundation

/// Streaming 100% offline CSV/JSON export directly from `ScannerEngineProtocol`.
public enum ExportService {
    public static func exportCSV(engine: ScannerEngineProtocol, rootId: UInt32, includeHidden: Bool, to url: URL) throws {
        FileManager.default.createFile(atPath: url.path, contents: nil)
        let fh = try FileHandle(forWritingTo: url)
        defer { try? fh.close() }

        fh.write(Data("path,allocated_bytes,type,flags\n".utf8))
        var stack: [UInt32] = [rootId]
        while let current = stack.popLast() {
            let total = engine.getChildCount(parentId: current, includeHidden: includeHidden)
            var offset: UInt32 = 0
            while Int(offset) < total {
                let page = engine.getChildren(parentId: current, offset: offset, limit: 128, includeHidden: includeHidden)
                if page.isEmpty { break }
                for item in page {
                    let path = engine.getFullPath(nodeId: item.id).replacingOccurrences(of: "\"", with: "\"\"")
                    let type = item.isVirtual ? "virtual" : (item.isDir ? "dir" : (item.isSymlink ? "symlink" : "file"))
                    let line = "\"\(path)\",\(item.sizeBytes),\(type),\(item.flags)\n"
                    fh.write(Data(line.utf8))
                    if item.isDir && !item.isVirtual {
                        stack.append(item.id)
                    }
                }
                offset += UInt32(page.count)
            }
        }
    }

    public static func exportJSON(engine: ScannerEngineProtocol, rootId: UInt32, includeHidden: Bool, to url: URL) throws {
        FileManager.default.createFile(atPath: url.path, contents: nil)
        let fh = try FileHandle(forWritingTo: url)
        defer { try? fh.close() }

        fh.write(Data("[\n".utf8))
        var first = true
        var stack: [UInt32] = [rootId]
        while let current = stack.popLast() {
            let total = engine.getChildCount(parentId: current, includeHidden: includeHidden)
            var offset: UInt32 = 0
            while Int(offset) < total {
                let page = engine.getChildren(parentId: current, offset: offset, limit: 128, includeHidden: includeHidden)
                if page.isEmpty { break }
                for item in page {
                    let path = engine.getFullPath(nodeId: item.id)
                        .replacingOccurrences(of: "\\", with: "\\\\")
                        .replacingOccurrences(of: "\"", with: "\\\"")
                    let type = item.isVirtual ? "virtual" : (item.isDir ? "dir" : (item.isSymlink ? "symlink" : "file"))
                    let prefix = first ? "  " : ",\n  "
                    first = false
                    let entry = "\(prefix){\"path\":\"\(path)\",\"allocated_bytes\":\(item.sizeBytes),\"type\":\"\(type)\",\"flags\":\(item.flags)}"
                    fh.write(Data(entry.utf8))
                    if item.isDir && !item.isVirtual {
                        stack.append(item.id)
                    }
                }
                offset += UInt32(page.count)
            }
        }
        fh.write(Data("\n]\n".utf8))
    }
}
