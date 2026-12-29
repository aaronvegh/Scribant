// The client core for a native app (decision 0174): the C functions that
// crates/scribant-bridge/src/ffi.rs defines, declared for Swift. Requests and
// answers are lines of JSON; src/lib.rs says what they are.
#ifndef SCRIBANT_BRIDGE_H
#define SCRIBANT_BRIDGE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/// The core, once started.
typedef struct ScribantBridge ScribantBridge;

/// Called with each line the core sends, on any thread. `line` is `length`
/// bytes of UTF-8 and is valid only until the call returns.
typedef void (*ScribantBridgeLine)(void *context, const uint8_t *line, size_t length);

/// Starts the core. `config` is `config_length` bytes of JSON. Returns null
/// when it could not start, having first sent {"event": "failed", "error": …}
/// to `callback`. `callback` must be safe to call from any thread, with
/// `context`, until scribant_bridge_stop has returned; it is not called after
/// that. It must not call scribant_bridge_stop itself.
ScribantBridge *scribant_bridge_start(const uint8_t *config, size_t config_length,
                                  ScribantBridgeLine callback, void *context);

/// Sends one request, a line of JSON. Its answer comes to the callback.
void scribant_bridge_send(const ScribantBridge *bridge, const uint8_t *line, size_t length);

/// Stops the core and frees it. `bridge` must not be used again. Once this
/// returns the callback is not called again. It must not be called from the
/// callback.
void scribant_bridge_stop(ScribantBridge *bridge);

#ifdef __cplusplus
}
#endif

#endif
