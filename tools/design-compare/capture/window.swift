// Small macOS helper: activate an app and list its on-screen windows.
//
//   window <pid> [--activate]
//
// Prints one line per normal (layer 0) window:
//   <window-id>\t<window-name>\t<width>x<height>
// Exits 0 when at least one window was found, 2 otherwise.
//
// Compile: swiftc -O window.swift -o out/bin/window

import AppKit
import CoreGraphics
import Foundation

let args = CommandLine.arguments
guard args.count >= 2, let pid = Int32(args[1]) else {
    FileHandle.standardError.write("usage: window <pid> [--activate]\n".data(using: .utf8)!)
    exit(64)
}

if args.contains("--activate"), let app = NSRunningApplication(processIdentifier: pid) {
    if #available(macOS 14.0, *) {
        app.activate(options: [.activateAllWindows])
    } else {
        app.activate(options: [.activateAllWindows, .activateIgnoringOtherApps])
    }
}

let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
guard let raw = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] else {
    FileHandle.standardError.write("cannot read CGWindowList (screen recording permission?)\n".data(using: .utf8)!)
    exit(1)
}

var found = 0
for win in raw {
    guard let owner = win[kCGWindowOwnerPID as String] as? Int, owner == Int(pid) else { continue }
    guard let layer = win[kCGWindowLayer as String] as? Int, layer == 0 else { continue }
    guard let number = win[kCGWindowNumber as String] as? Int else { continue }
    let bounds = win[kCGWindowBounds as String] as? [String: Any] ?? [:]
    let width = (bounds["Width"] as? Double).map { Int($0.rounded()) } ?? 0
    let height = (bounds["Height"] as? Double).map { Int($0.rounded()) } ?? 0
    let name = win[kCGWindowName as String] as? String ?? ""
    let isNamedWindow = !name.isEmpty
    if !isNamedWindow && (width < 100 || height < 100) { continue } // tooltips, menus, shadows
    print("\(number)\t\(name)\t\(width)x\(height)")
    found += 1
}
exit(found > 0 ? 0 : 2)
