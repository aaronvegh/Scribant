/// The product's name (decision 0195), in the one place the code says it: `scribant` elsewhere
/// is a code name (0175). `build.sh` reads it from here for the app's bundle.
public enum Product {
    public static let name = "Scribant"
    /// The public website, as people read it, and the pages the app opens there.
    static let site = "scribant.app"
    static let tryPage = "https://scribant.app/try/"
    static let installPage = "https://scribant.app/docs/getting-started/installing/"
    static let upgradePage = "https://scribant.app/docs/running/upgrading/#upgrade-from-admin"
    static func releasePage(_ version: String) -> String { "https://scribant.app/releases/\(version)/" }
}
