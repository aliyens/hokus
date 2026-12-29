#import <AppKit/AppKit.h>
#import "macos_shim.h"

#include <signal.h>
#include <fcntl.h>
#include <stdlib.h>
#include <sys/file.h>
#include <unistd.h>

static NSTask *g_settings_task = nil;
static BOOL g_quit_after_settings = NO;
static BOOL g_engine_ready = NO;
static NSString *g_config_path = nil;
static NSString *g_state_path = nil;
static NSDate *g_config_mtime = nil;
static int32_t g_trigger = -1;
static uint64_t g_chord = 0;
static BOOL g_enabled = NO;
static NSString *g_icon_kind = @"Default";
static NSString *g_icon_value = @"";
static BOOL g_template_icon = YES;
static int g_helper_lock_fd = -1;

static NSString *config_path(void) {
    const char *home_env = getenv("HOME");
    NSString *home = home_env ? [NSString stringWithUTF8String:home_env] : NSHomeDirectory();
    return [home stringByAppendingPathComponent:@".config/hokus/config.toml"];
}

static NSString *state_path(void) {
    return [[config_path() stringByDeletingLastPathComponent]
        stringByAppendingPathComponent:@"helper-runtime.conf"];
}

static BOOL acquire_helper_lock(void) {
    const char *home_env = getenv("HOME");
    NSString *home = home_env ? [NSString stringWithUTF8String:home_env] : NSHomeDirectory();
    NSString *dir = [home stringByAppendingPathComponent:@"Library/Caches/Hokus"];
    NSError *error = nil;
    if (![[NSFileManager defaultManager] createDirectoryAtPath:dir
                                  withIntermediateDirectories:YES
                                                   attributes:nil
                                                        error:&error]) {
        NSLog(@"Hokus could not create its helper lock directory: %@", error);
        return NO;
    }
    NSString *path = [dir stringByAppendingPathComponent:@"background-helper.lock"];
    g_helper_lock_fd = open(path.fileSystemRepresentation, O_CREAT | O_RDWR, 0600);
    if (g_helper_lock_fd < 0) return NO;
    if (flock(g_helper_lock_fd, LOCK_EX | LOCK_NB) != 0) {
        close(g_helper_lock_fd);
        g_helper_lock_fd = -1;
        return NO;
    }
    return YES;
}

static NSString *settings_executable(void) {
    return [[[NSBundle mainBundle] bundlePath]
        stringByAppendingPathComponent:@"Contents/MacOS/hokus-settings"];
}

static BOOL run_blood_mode(NSString *mode) {
    NSTask *task = [[NSTask alloc] init];
    task.executableURL = [NSURL fileURLWithPath:settings_executable()];
    task.arguments = @[mode];
    task.standardOutput = [NSFileHandle fileHandleWithNullDevice];
    NSError *error = nil;
    if (![task launchAndReturnError:&error]) {
        NSLog(@"Hokus helper could not launch Blood %@: %@", mode, error);
        return NO;
    }
    [task waitUntilExit];
    if (task.terminationStatus != 0) {
        NSLog(@"Hokus Blood helper command %@ exited with %d", mode, task.terminationStatus);
        return NO;
    }
    return YES;
}

static BOOL read_runtime_state(void) {
    NSError *error = nil;
    NSString *state = [NSString stringWithContentsOfFile:g_state_path
                                                encoding:NSUTF8StringEncoding
                                                   error:&error];
    if (!state) {
        NSLog(@"Hokus helper could not read runtime state: %@", error);
        return NO;
    }
    BOOL found_trigger = NO, found_chord = NO;
    for (NSString *line in [state componentsSeparatedByCharactersInSet:
                            [NSCharacterSet newlineCharacterSet]]) {
        NSRange separator = [line rangeOfString:@"="];
        if (separator.location == NSNotFound) continue;
        NSString *key = [line substringToIndex:separator.location];
        NSString *value = [line substringFromIndex:separator.location + 1];
        if ([key isEqualToString:@"enabled"]) {
            g_enabled = [value isEqualToString:@"true"];
        } else if ([key isEqualToString:@"trigger"]) {
            g_trigger = (int32_t)value.intValue;
            found_trigger = YES;
        } else if ([key isEqualToString:@"chord"]) {
            unsigned long long parsed = 0;
            NSScanner *scanner = [NSScanner scannerWithString:value];
            if (![scanner scanUnsignedLongLong:&parsed] || !scanner.isAtEnd) return NO;
            g_chord = (uint64_t)parsed;
            found_chord = YES;
        } else if ([key isEqualToString:@"icon_kind"]) {
            g_icon_kind = value;
        } else if ([key isEqualToString:@"icon_value"]) {
            g_icon_value = value;
        } else if ([key isEqualToString:@"template"]) {
            g_template_icon = [value isEqualToString:@"true"];
        }
    }
    if ([g_icon_kind isEqualToString:@"Emoji"]) {
        (void)hokus_tray_set_title(g_icon_value.UTF8String);
    } else if ([g_icon_kind isEqualToString:@"SfSymbol"]) {
        (void)hokus_tray_set_sf_symbol(g_icon_value.UTF8String, g_template_icon);
    } else if ([g_icon_kind isEqualToString:@"CustomImage"]) {
        (void)hokus_tray_set_image_file(g_icon_value.UTF8String, g_template_icon);
    } else {
        NSString *icon = [[[NSBundle mainBundle] resourcePath] stringByAppendingPathComponent:@"menubar.png"];
        if (access(icon.fileSystemRepresentation, R_OK) == 0) {
            (void)hokus_tray_set_image_file(icon.fileSystemRepresentation, true);
        } else {
            (void)hokus_tray_set_sf_symbol("command.square.fill", true);
        }
    }
    return found_trigger && found_chord;
}

static void reload_background_config(void) {
    if (!run_blood_mode(@"--helper-start") || !read_runtime_state()) {
        g_trigger = -1;
        g_chord = 0;
        g_enabled = NO;
    }
    hokus_c_chord_reset(g_trigger, g_chord);
    hokus_tray_set_enabled(g_enabled);
    NSDictionary *attrs = [[NSFileManager defaultManager] attributesOfItemAtPath:g_config_path error:nil];
    g_config_mtime = attrs[NSFileModificationDate];
}

static void start_background_engine(void) {
    reload_background_config();
    if (!g_engine_ready) {
        (void)hokus_event_tap_start();
        (void)hokus_watchdog_start();
        g_engine_ready = YES;
    }
    hokus_event_tap_configure(g_trigger, g_chord);
}

static void stop_background_engine(void) {
    if (!g_engine_ready) return;
    hokus_event_tap_stop();
    hokus_watchdog_stop();
    g_engine_ready = NO;
}

static void resume_after_settings(void) {
    g_settings_task = nil;
    if (g_quit_after_settings) {
        [NSApp terminate:nil];
        return;
    }
    start_background_engine();
}

static void open_settings_session(void) {
    if (g_settings_task) return;
    stop_background_engine();
    NSTask *task = [[NSTask alloc] init];
    task.executableURL = [NSURL fileURLWithPath:settings_executable()];
    task.arguments = @[@"--settings-session"];
    task.terminationHandler = ^(NSTask *finished) {
        (void)finished;
        dispatch_async(dispatch_get_main_queue(), ^{ resume_after_settings(); });
    };
    NSError *error = nil;
    if (![task launchAndReturnError:&error]) {
        NSLog(@"Hokus could not open Settings: %@", error);
        start_background_engine();
        return;
    }
    g_settings_task = task;
}

static void toggle_enabled(void) {
    if (g_settings_task) return;
    if (run_blood_mode(@"--helper-toggle") && read_runtime_state()) {
        hokus_c_chord_reset(g_trigger, g_chord);
        hokus_event_tap_configure(g_trigger, g_chord);
        hokus_tray_set_enabled(g_enabled);
    }
}

static void probe_tray_action(int32_t action) {
    if (action == HOKUS_TRAY_TOGGLE_ENABLED) {
        toggle_enabled();
    } else if (action == HOKUS_TRAY_OPEN_SETTINGS) {
        open_settings_session();
    } else if (action == HOKUS_TRAY_QUIT) {
        if (g_settings_task) {
            g_quit_after_settings = YES;
            [g_settings_task terminate];
        } else {
            [NSApp terminate:nil];
        }
    }
}

@interface HokusBackgroundDelegate : NSObject <NSApplicationDelegate>
@end

@implementation HokusBackgroundDelegate
- (void)applicationWillTerminate:(NSNotification *)notification {
    (void)notification;
    stop_background_engine();
    (void)run_blood_mode(@"--helper-stop");
    hokus_tray_destroy();
    if (g_helper_lock_fd >= 0) {
        close(g_helper_lock_fd);
        g_helper_lock_fd = -1;
    }
}
@end

static void poll_helper(void) {
    if (hokus_signals_take_terminated()) {
        if (g_settings_task) {
            g_quit_after_settings = YES;
            [g_settings_task terminate];
            return;
        }
        [NSApp terminate:nil];
        return;
    }
    if (g_settings_task) return;

    NSDictionary *attrs = [[NSFileManager defaultManager] attributesOfItemAtPath:g_config_path error:nil];
    NSDate *mtime = attrs[NSFileModificationDate];
    if (mtime && (!g_config_mtime || [mtime compare:g_config_mtime] == NSOrderedDescending)) {
        g_config_mtime = mtime;
        start_background_engine();
    }
    if (g_engine_ready && hokus_watchdog_take_pending()) {
        hokus_event_tap_stop();
        reload_background_config();
        (void)hokus_event_tap_start();
        hokus_event_tap_configure(g_trigger, g_chord);
    }
    if (hokus_take_open_on_launch()) open_settings_session();
}

int main(void) {
    @autoreleasepool {
        if (!acquire_helper_lock()) return 0;
        NSApplication *app = [NSApplication sharedApplication];
        [app setActivationPolicy:NSApplicationActivationPolicyAccessory];
        HokusBackgroundDelegate *delegate = [[HokusBackgroundDelegate alloc] init];
        app.delegate = delegate;

        g_config_path = config_path();
        g_state_path = state_path();
        NSDictionary *attrs = [[NSFileManager defaultManager] attributesOfItemAtPath:g_config_path error:nil];
        g_config_mtime = attrs[NSFileModificationDate];

        if (hokus_tray_init(false, probe_tray_action) != 0) return 1;
        (void)hokus_tray_set_sf_symbol("command.square.fill", true);
        hokus_signals_install();
        hokus_observe_launch();
        start_background_engine();

        [NSTimer scheduledTimerWithTimeInterval:1.0 repeats:YES block:^(NSTimer *timer) {
            (void)timer;
            poll_helper();
        }];
        [app run];
    }
    return 0;
}
