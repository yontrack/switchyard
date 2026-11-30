// Prints the window number of the main on-screen window owned by a process, for
// `screencapture -l`. Usage: swift scripts/window-id.swift <pid>
// Exits 1 with nothing printed when that process has no such window yet.
//
// Reads only the window list's owner PID, layer, bounds and number, which macOS gives
// without the Screen Recording permission.
import CoreGraphics
import Foundation

guard CommandLine.arguments.count == 2, let pid = Int(CommandLine.arguments[1]) else {
    FileHandle.standardError.write("usage: window-id.swift <pid>\n".data(using: .utf8)!)
    exit(2)
}

let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
let windows = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] ?? []
let candidates = windows.filter { window in
    (window[kCGWindowOwnerPID as String] as? Int) == pid
        && (window[kCGWindowLayer as String] as? Int) == 0
}
// The largest one is the main window (menus and tooltips are small or on other layers).
func area(_ window: [String: Any]) -> Double {
    guard let bounds = window[kCGWindowBounds as String] as? [String: Double] else { return 0 }
    return (bounds["Width"] ?? 0) * (bounds["Height"] ?? 0)
}
guard let main = candidates.max(by: { area($0) < area($1) }), area(main) > 10_000,
    let number = main[kCGWindowNumber as String] as? Int
else {
    exit(1)
}
print(number)
