//! The words of a pushed notification's alert, from the app's own Fluent messages (spec 9.4,
//! decision 0144): the same messages, chosen the same way, as the Mac's alerts
//! (`apps/client/src/notifications.ts`, decision 0048).

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use scribant_client_core::push::Pushed;
use serde::Serialize;
use unic_langid::LanguageIdentifier;

/// The app's English messages, as the build found them.
const ENGLISH: &str = include_str!("../../../apps/client/locales/en/app.ftl");

/// A notification's alert, as the extension shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Alert {
    /// What happened, such as "Ada mentioned you".
    pub title: String,
    /// The org it happened in, as the Mac's alerts show it.
    pub subtitle: String,
    /// Where, or what.
    pub body: String,
    /// How many of the person's notifications in this account are unread.
    pub unread: u32,
    /// The account it came to on this phone, so that touching it opens that account.
    pub account: String,
    /// The notification.
    pub notification: String,
    /// What it is about, so that touching it opens that.
    pub object: String,
}

/// The app's messages in one language.
pub struct Words {
    bundle: FluentBundle<FluentResource>,
}

impl std::fmt::Debug for Words {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Words").finish_non_exhaustive()
    }
}

impl Words {
    /// The app's English messages. The app has no other language yet.
    ///
    /// # Errors
    /// If the messages cannot be read, which the tests rule out for the build's own.
    pub fn english() -> Result<Self, String> {
        let resource = FluentResource::try_new(ENGLISH.to_owned())
            .map_err(|(_, errors)| format!("the app's messages: {errors:?}"))?;
        let english: LanguageIdentifier = "en".parse().map_err(|e| format!("a language: {e}"))?;
        let mut bundle = FluentBundle::new(vec![english]);
        // An alert is plain text: no direction marks around the names put in it.
        bundle.set_use_isolating(false);
        bundle
            .add_resource(resource)
            .map_err(|errors| format!("the app's messages: {errors:?}"))?;
        Ok(Self { bundle })
    }

    /// The message `id`, with `args`. A message that is missing is its id, which the tests
    /// rule out for every one used here.
    fn say(&self, id: &str, args: &[(&str, &str)]) -> String {
        let Some(pattern) = self.bundle.get_message(id).and_then(|m| m.value()) else {
            return id.to_owned();
        };
        let mut fluent = FluentArgs::new();
        for (name, value) in args {
            fluent.set(*name, FluentValue::from(*value));
        }
        let mut errors = Vec::new();
        self.bundle
            .format_pattern(pattern, Some(&fluent), &mut errors)
            .into_owned()
    }

    /// What is shown when the extension runs out of time before it has fetched anything: the
    /// org's name, which it knows before it starts, or none.
    #[must_use]
    pub fn fallback(&self, org: Option<&str>) -> String {
        match org {
            Some(org) if !org.trim().is_empty() => {
                self.say("notify-new-activity-in", &[("org", org.trim())])
            }
            _ => self.say("notify-new-activity", &[]),
        }
    }

    /// What iOS shows if the extension does not run at all: the push's `PUSH_NEW_ACTIVITY`,
    /// which the app's string catalogue holds; a test keeps the two the same.
    #[must_use]
    pub fn new_activity(&self) -> String {
        self.say("notify-new-activity", &[])
    }

    /// The alert for `pushed`, chosen as `alertFor` chooses the Mac's.
    #[must_use]
    pub fn alert(&self, pushed: &Pushed) -> Alert {
        let object = pushed
            .object_name
            .clone()
            .unwrap_or_else(|| self.say("object-untitled", &[]));
        let actor = pushed.actor_name.as_deref();
        let by = |named: &str, someone: &str| match actor {
            Some(actor) => self.say(named, &[("actor", actor)]),
            None => self.say(someone, &[]),
        };
        // Where it is, as decision 0048 words it: "in Roadmap". The object itself is often a
        // message, with no name: its conversation's is the one. A direct conversation has none
        // to give, and its title says enough.
        let place = (!pushed.in_direct).then(|| {
            pushed
                .place_name
                .clone()
                .unwrap_or_else(|| self.say("object-untitled", &[]))
        });
        let in_object = || {
            place
                .as_ref()
                .map(|place| self.say("notify-in", &[("object", place)]))
                .unwrap_or_default()
        };
        let (title, body) = match pushed.trigger.as_str() {
            "mention" => (by("notify-mention", "notify-mention-someone"), in_object()),
            "share" => (by("notify-share", "notify-share-someone"), object.clone()),
            "message" => (by("notify-message", "notify-message-someone"), in_object()),
            "reply" => (by("notify-reply", "notify-reply-someone"), in_object()),
            "activity" => (
                by("notify-activity", "notify-activity-someone"),
                in_object(),
            ),
            "mail" => (by("notify-mail", "notify-mail-someone"), object.clone()),
            "reminder" => (self.say("notify-reminder", &[]), object.clone()),
            "not_sent" => (
                self.say("notify-not-sent", &[]),
                place.as_ref().map_or_else(
                    || self.say("notify-not-sent-kept-direct", &[]),
                    |place| self.say("notify-not-sent-kept", &[("object", place)]),
                ),
            ),
            // For those who run the org (spec 4.11, 10.1): the actor is who it is about.
            "device_waiting" => (
                by("notify-device-waiting", "notify-device-waiting-someone"),
                self.say("notify-device-waiting-where", &[]),
            ),
            "emergency_access" => (
                by("notify-emergency-access", "notify-emergency-access-someone"),
                object.clone(),
            ),
            "emergency_request" => (
                by(
                    "notify-emergency-request",
                    "notify-emergency-request-someone",
                ),
                self.say("notify-emergency-request-where", &[]),
            ),
            // An app's own title and text are its own words, shown as they are.
            "app" => (
                pushed
                    .title
                    .clone()
                    .unwrap_or_else(|| self.say("notify-app", &[])),
                pushed.text.clone().unwrap_or_else(|| object.clone()),
            ),
            _ => (self.say("notify-other", &[]), object.clone()),
        };
        Alert {
            title,
            subtitle: pushed.org_name.clone(),
            body,
            unread: pushed.unread,
            account: pushed.account.clone(),
            notification: pushed.notification.clone(),
            object: pushed.object.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    fn pushed(trigger: &str, actor: Option<&str>, object: Option<&str>) -> Pushed {
        Pushed {
            account: "account".into(),
            org_name: "Acme".into(),
            notification: "n".into(),
            trigger: trigger.into(),
            object: "o".into(),
            object_name: object.map(str::to_owned),
            place_name: object.map(str::to_owned),
            in_direct: false,
            actor_name: actor.map(str::to_owned),
            title: None,
            text: None,
            unread: 3,
        }
    }

    fn words(trigger: &str, actor: Option<&str>, object: Option<&str>) -> (String, String) {
        let alert = Words::english()
            .unwrap()
            .alert(&pushed(trigger, actor, object));
        (alert.title, alert.body)
    }

    #[test]
    fn each_kind_is_worded_as_the_macs_alert_is() {
        let s = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(
            words("mention", Some("Ada"), Some("general")),
            s("Ada mentioned you", "in general")
        );
        assert_eq!(
            words("mention", None, Some("general")),
            s("You were mentioned", "in general")
        );
        assert_eq!(
            words("share", Some("Ada"), Some("Plan")),
            s("Ada shared something with you", "Plan")
        );
        assert_eq!(
            words("message", Some("Ada"), None),
            s("Ada sent you a message", "in Untitled")
        );
        assert_eq!(
            words("reply", None, Some("general")),
            s("New reply in a thread", "in general")
        );
        assert_eq!(
            words("activity", Some("Ada"), Some("general")),
            s("Ada posted", "in general")
        );
        assert_eq!(
            words("mail", None, Some("Invoice")),
            s("You have new mail", "Invoice")
        );
        assert_eq!(
            words("reminder", None, Some("Call Ben")),
            s("Reminder", "Call Ben")
        );
        assert_eq!(
            words("not_sent", None, Some("general")),
            s(
                "Your scheduled message wasn't sent",
                "It's still a draft in general"
            )
        );
        assert_eq!(
            words("device_waiting", Some("Ben"), Some("Acme")),
            s(
                "Ben's new device is waiting for approval",
                "Approve it or turn it down in Admin, under Devices."
            )
        );
        assert_eq!(
            words("emergency_access", Some("Dee"), Some("Board")),
            s("Dee took emergency access", "Board")
        );
        assert_eq!(
            words("emergency_request", None, Some("Acme")),
            s(
                "Someone asks for emergency access",
                "Approve or refuse it in Admin, under Emergency Access."
            )
        );
        assert_eq!(
            words("something new", Some("Ada"), Some("general")),
            s("New notification", "general")
        );
    }

    #[test]
    fn a_message_is_where_its_conversation_is() {
        let w = Words::english().unwrap();
        // The object is the message, with no name; the place is its channel's (decision 0048).
        let mut mention = pushed("mention", Some("Ada"), None);
        mention.place_name = Some("home".into());
        assert_eq!(w.alert(&mention).body, "in home");
        // A direct conversation has no name: the title says it all.
        let mut direct = pushed("message", Some("Ada"), None);
        direct.in_direct = true;
        assert_eq!(w.alert(&direct).title, "Ada sent you a message");
        assert_eq!(w.alert(&direct).body, "");
        let mut draft = pushed("not_sent", None, None);
        draft.in_direct = true;
        assert_eq!(w.alert(&draft).body, "It's still a draft");
    }

    #[test]
    fn an_apps_notification_is_in_its_own_words() {
        let w = Words::english().unwrap();
        let mut app = pushed("app", None, Some("main"));
        assert_eq!(w.alert(&app).title, "An app notified you");
        assert_eq!(w.alert(&app).body, "main");
        app.title = Some("Build failed".into());
        app.text = Some("on main".into());
        let alert = w.alert(&app);
        assert_eq!(
            (alert.title.as_str(), alert.body.as_str()),
            ("Build failed", "on main")
        );
    }

    #[test]
    fn the_alert_carries_its_org_count_and_what_to_open() {
        let alert =
            Words::english()
                .unwrap()
                .alert(&pushed("mention", Some("Ada"), Some("general")));
        assert_eq!(alert.subtitle, "Acme");
        assert_eq!(alert.unread, 3);
        assert_eq!(
            (
                alert.account.as_str(),
                alert.notification.as_str(),
                alert.object.as_str()
            ),
            ("account", "n", "o")
        );
    }

    #[test]
    fn the_native_apps_catalogue_has_the_fluent_message() {
        let catalogue: serde_json::Value =
            serde_json::from_str(include_str!("../../../apps/mac/Localizable.xcstrings")).unwrap();
        let value = &catalogue["strings"]["PUSH_NEW_ACTIVITY"]["localizations"]["en"]["stringUnit"]
            ["value"];
        let words = Words::english().unwrap().new_activity();
        assert_eq!(
            value.as_str(),
            Some(words.as_str()),
            "apps/mac/Localizable.xcstrings's PUSH_NEW_ACTIVITY should be {words:?}"
        );
    }

    #[test]
    fn running_out_of_time_names_the_org_if_it_can() {
        let w = Words::english().unwrap();
        assert_eq!(w.fallback(Some("Acme")), "New activity in Acme");
        assert_eq!(w.fallback(Some(" ")), "New activity");
        assert_eq!(w.fallback(None), "New activity");
        assert_eq!(w.new_activity(), "New activity");
    }
}
