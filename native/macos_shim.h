#ifndef HOKUS_MACOS_SHIM_H
#define HOKUS_MACOS_SHIM_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// Tray actions delivered to Blood.
enum {
    HOKUS_TRAY_TOGGLE_ENABLED = 1,
    HOKUS_TRAY_OPEN_SETTINGS  = 2,
    HOKUS_TRAY_QUIT           = 3,
};

// Event types matching CGEventType subset used by Hokus.
enum {
    HOKUS_EVT_KEY_DOWN      = 10,
    HOKUS_EVT_KEY_UP        = 11,
    HOKUS_EVT_FLAGS_CHANGED = 12,
};

// Return value for HokusTapCallback.
enum {
    HOKUS_TAP_KEEP       = 0,
    HOKUS_TAP_DROP       = 1,
    HOKUS_TAP_KEEP_FLAGS = 2,
};

typedef struct {
    uint16_t keycode;
    uint8_t  key_down;
    uint8_t  _pad[5];
    uint64_t flags;
} HokusSynthEvent;

// Optional callback used when benchmarking / running Blood's @export chord handler.
// Returns HOKUS_TAP_KEEP, HOKUS_TAP_DROP, or HOKUS_TAP_KEEP_FLAGS.
// Writes up to 5 synthesized FlagsChanged events into out_events and stores count in out_count.
typedef int32_t (*HokusTapCallback)(
    uint16_t keycode,
    uint32_t kind,
    uint64_t flags,
    uint64_t *out_flags,
    HokusSynthEvent *out_events,
    uint32_t *out_count
);

typedef void (*HokusTrayCallback)(int32_t action);
typedef void (*HokusVoidCallback)(void);

// Instance lock (flock)
int32_t hokus_acquire_instance_lock(void);
void    hokus_release_instance_lock(void);

// Permissions
bool hokus_check_accessibility(void);
bool hokus_check_input_monitoring(void);
void hokus_open_accessibility(void);
void hokus_open_input_monitoring(void);

// App activation policy & window chrome
void hokus_set_accessory(bool accessory, const char *dock_icon_path);
void hokus_configure_titlebar(void);
void hokus_app_pump(uint32_t wait_ms);
void hokus_memory_pressure_relief(void);
void hokus_show_error_alert(const char *title, const char *message);
int32_t hokus_pick_icon_file(char *out_buf, uint64_t out_cap);
void hokus_observe_minimize(void);
bool hokus_take_minimized(void);

// Menu bar status item
int32_t hokus_tray_init(bool enabled, HokusTrayCallback cb);
int32_t hokus_tray_take_action(void);
void    hokus_tray_set_enabled(bool enabled);
int32_t hokus_tray_set_title(const char *title);
int32_t hokus_tray_set_sf_symbol(const char *name, bool is_template);
int32_t hokus_tray_set_image_file(const char *path, bool is_template);
int32_t hokus_tray_set_rgba(const uint8_t *rgba, uint32_t width, uint32_t height, bool is_template);
void    hokus_tray_destroy(void);

// Login item / Launch at login (SMAppService)
bool    hokus_autostart_enabled(void);
int32_t hokus_autostart_set(bool enable, bool interactive, char *err_buf, uint64_t err_cap);
bool    hokus_autostart_launched_at_login(void);
bool    hokus_take_open_on_launch(void);
void    hokus_observe_launch(void);
void    hokus_remove_legacy_agent(void);
bool    hokus_has_legacy_agent(void);

// HID & Wake Watchdog + async-signal-safe termination pipe
int32_t hokus_watchdog_start(void);
bool    hokus_watchdog_take_pending(void);
void    hokus_watchdog_stop(void);
void    hokus_signals_install(void);
bool    hokus_signals_take_terminated(void);
int32_t hokus_signals_fd(void);

// CGEventTap engine
// If cb is non-NULL, runs cb on each event (for benchmarking / Blood callback mode).
// If cb is NULL, runs the built-in C fast-path transition engine.
int32_t hokus_event_tap_start(void);
void    hokus_event_tap_set_callback(HokusTapCallback cb);
void    hokus_event_tap_configure(int32_t trigger_keycode, uint64_t chord_flags);
bool    hokus_event_tap_ready(void);
void    hokus_event_tap_stop(void);

// Durable atomic file write (temp file in same dir + write + fsync + rename + dir fsync)
int32_t hokus_write_file_atomic(const char *path, const uint8_t *data, uint64_t len);

// Simple C hot-path transition function exposed for direct micro-benchmarking against Blood @export.
int32_t hokus_c_chord_handle(
    uint16_t keycode,
    uint32_t kind,
    uint64_t flags,
    uint64_t *out_flags,
    HokusSynthEvent *out_events,
    uint32_t *out_count
);
void hokus_c_chord_reset(int32_t trigger_keycode, uint64_t chord_flags);

// Main-loop event pump for non-UI/hybrid loops (returns 0 cleanly after waking).
uint64_t hokus_now_ns(void);

#ifdef __cplusplus
}
#endif

#endif // HOKUS_MACOS_SHIM_H
