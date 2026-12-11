import Foundation

/// Demo rating boards for the mock backend (the same fixture names as
/// the mock server player list), so the Rating screen renders in demo
/// instead of refusing as unsupported.
extension MockLauncherBackend {
    public func serverRating() -> ServerRating {
        func entries(_ rows: [(String, UInt64)]) -> [ServerRating.Entry] {
            rows.enumerated().map { ServerRating.Entry(rank: $0.offset + 1, username: $0.element.0, value: $0.element.1) }
        }
        return ServerRating(boards: [
            .playtime: entries([
                ("Nikki", 1_240 * 3600), ("Steve", 980 * 3600), ("Alex", 870 * 3600),
                ("Kai", 640 * 3600), ("Mira", 512 * 3600), ("Dima", 431 * 3600),
                ("Lera", 388 * 3600), ("Sasha", 301 * 3600),
            ]),
            .deaths: entries([
                ("Steve", 412), ("Dima", 377), ("Alex", 301), ("Nikki", 268),
                ("Kai", 240), ("Sasha", 198), ("Mira", 176), ("Lera", 154),
            ]),
            .blocksMined: entries([
                ("Alex", 982_400), ("Nikki", 910_220), ("Kai", 845_010), ("Steve", 733_900),
                ("Dima", 612_450), ("Mira", 540_120), ("Lera", 402_870), ("Sasha", 315_000),
            ]),
            .distance: entries([
                ("Kai", 8_420_000_00), ("Nikki", 7_910_500_00), ("Steve", 6_204_800_00),
                ("Alex", 5_877_300_00), ("Mira", 4_310_600_00), ("Dima", 3_905_200_00),
                ("Sasha", 2_760_100_00), ("Lera", 2_104_900_00),
            ]),
        ])
    }
}
