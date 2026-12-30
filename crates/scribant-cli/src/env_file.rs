//! The install's `.env`, which names its images and what Compose runs.

/// The setting that names the package's optional services an install runs.
const PROFILES: &str = "COMPOSE_PROFILES";

/// `.env`'s text with `profile` among the services it turns on, or without it. The line's
/// other profiles, and every other line, stay as they are.
pub(crate) fn with_profile(text: &str, profile: &str, on: bool) -> String {
    let value = text
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix(PROFILES)?.strip_prefix('='))
        .unwrap_or("");
    let mut profiles: Vec<&str> = value
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty() && *p != profile)
        .collect();
    if on {
        profiles.push(profile);
    }
    let mut new: String = text
        .lines()
        .filter(|line| !line.starts_with(&format!("{PROFILES}=")))
        .flat_map(|line| [line, "\n"])
        .collect();
    if !profiles.is_empty() {
        for part in [PROFILES, "=", &profiles.join(","), "\n"] {
            new.push_str(part);
        }
    }
    new
}

#[cfg(test)]
mod tests {
    use super::with_profile;

    #[test]
    fn a_profile_is_turned_on_and_off_and_the_rest_stays() {
        let on = with_profile("A=1\n", "upgrades", true);
        assert_eq!(on, "A=1\nCOMPOSE_PROFILES=upgrades\n");
        assert_eq!(with_profile(&on, "upgrades", true), on);
        assert_eq!(
            with_profile("COMPOSE_PROFILES=mail\nA=1", "upgrades", true),
            "A=1\nCOMPOSE_PROFILES=mail,upgrades\n"
        );
        assert_eq!(
            with_profile("COMPOSE_PROFILES=mail,upgrades\n", "upgrades", false),
            "COMPOSE_PROFILES=mail\n"
        );
        assert_eq!(with_profile(&on, "upgrades", false), "A=1\n");
        assert_eq!(with_profile("", "mail", true), "COMPOSE_PROFILES=mail\n");
    }
}
