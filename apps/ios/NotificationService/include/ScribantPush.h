// The Rust half of the Notification Service Extension (crates/scribant-push-extension, decision
// 0144). Each string returned is freed with scribant_push_free, once.
#ifndef SCRIBANT_PUSH_H
#define SCRIBANT_PUSH_H

// Signs in as `device`, fetches `notification` and words its alert, within 20 seconds.
// Returns JSON: {"alert": {...}} or {"error": "..."}.
char *scribant_push_alert(const char *device, const char *notification, const char *keychain_group);

// "New activity in" and the org's name, if the app kept it for `device`.
char *scribant_push_fallback(const char *device, const char *keychain_group);

void scribant_push_free(char *text);

#endif
