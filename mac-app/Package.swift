// swift-tools-version: 5.10
import PackageDescription

let packageDir = Context.packageDirectory
let scannerLibDir = "\(packageDir)/../scanner-core/target/current"

let package = Package(
    name: "DiamondDisk",
    platforms: [
        .macOS(.v13)
    ],
    products: [
        .executable(name: "DiamondDisk", targets: ["DiamondDisk"]),
        .executable(name: "DiamondDiskHelper", targets: ["DiamondDiskHelper"]),
    ],
    targets: [
        .target(
            name: "CScannerCore",
            path: "Sources/CScannerCore",
            publicHeadersPath: ".",
            linkerSettings: [
                .unsafeFlags(["-L\(scannerLibDir)"]),
                .linkedLibrary("scanner_core"),
                .linkedFramework("DiskArbitration"),
                .linkedFramework("IOKit"),
                .linkedFramework("Quartz"),
                .linkedFramework("AppKit"),
                .linkedFramework("UniformTypeIdentifiers"),
                .linkedFramework("ServiceManagement"),
                .linkedFramework("LocalAuthentication"),
                .linkedFramework("Security"),
                .linkedFramework("UserNotifications"),
                .linkedFramework("CoreServices"),
            ]
        ),
        .target(
            name: "DiamondDiskShared",
            dependencies: ["CScannerCore"],
            path: "Sources/DiamondDiskShared"
        ),
        .executableTarget(
            name: "DiamondDisk",
            dependencies: ["CScannerCore", "DiamondDiskShared"],
            path: "Sources/DiamondDisk"
        ),
        .executableTarget(
            name: "DiamondDiskHelper",
            dependencies: ["CScannerCore", "DiamondDiskShared"],
            path: "Sources/DiamondDiskHelper"
        ),
        .testTarget(
            name: "DiamondDiskTests",
            dependencies: ["DiamondDisk", "DiamondDiskShared", "CScannerCore"],
            path: "Tests/DiamondDiskTests"
        ),
    ]
)
