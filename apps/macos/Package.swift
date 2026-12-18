// swift-tools-version: 6.0
// Generated/ comes from scripts/build.sh and is never checked in.
import PackageDescription

let package = Package(
    name: "Turnlilt",
    platforms: [.macOS(.v14)],
    targets: [
        .binaryTarget(
            name: "turnlilt_bindingsFFI",
            path: "Generated/turnlilt_bindingsFFI.xcframework"
        ),
        .target(
            name: "TurnliltBindings",
            dependencies: ["turnlilt_bindingsFFI"],
            path: "Generated/Sources/TurnliltBindings"
        ),
        .executableTarget(
            name: "Turnlilt",
            dependencies: ["TurnliltBindings"]
        ),
        .testTarget(
            name: "TurnliltTests",
            dependencies: ["Turnlilt", "TurnliltBindings"]
        ),
    ]
)
