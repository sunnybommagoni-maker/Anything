// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "AnythingKit",
    platforms: [
        .iOS(.v16),
        .macOS(.v13),
    ],
    products: [
        .library(name: "AnythingKit", targets: ["AnythingKit"]),
    ],
    targets: [
        .target(
            name: "AnythingKit",
            path: "Sources/AnythingKit"
        ),
        .testTarget(
            name: "AnythingKitTests",
            dependencies: ["AnythingKit"],
            path: "Tests/AnythingKitTests"
        ),
    ]
)
