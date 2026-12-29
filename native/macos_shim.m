#import "macos_shim.h"

#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <CoreGraphics/CoreGraphics.h>
#import <IOKit/hid/IOHIDLib.h>
#import <IOKit/hidsystem/IOHIDLib.h>
#import <ServiceManagement/ServiceManagement.h>

#include <errno.h>
#include <fcntl.h>
#include <malloc/malloc.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

// CGEventFlags constants (matching macOS Quartz headers)
static const uint64_t kFlagShift     = 0x00020000ULL;
static const uint64_t kFlagControl   = 0x00040000ULL;
static const uint64_t kFlagAlternate = 0x00080000ULL;
static const uint64_t kFlagCommand   = 0x00100000ULL;
static const uint64_t kFlagFn        = 0x00800000ULL;

// ============================================================================
// Helpers
// ============================================================================

static void copy_cstr_to_buf(const char *src, char *buf, uint64_t cap) {
    if (!buf || cap == 0) return;
    if (!src) {
        buf[0] = '\0';
        return;
    }
    size_t n = strlen(src);
    if (n >= cap) n = (size_t)(cap - 1);
    memcpy(buf, src, n);
    buf[n] = '\0';
}

uint64_t hokus_now_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000000000ULL + (uint64_t)ts.tv_nsec;
}

// ============================================================================
// Instance lock
// ============================================================================

static int g_lock_fd = -1;

int32_t hokus_acquire_instance_lock(void) {
    const char *home = getenv("HOME");
    if (!home || !home[0]) return -1;

    char dir[1024];
    int dn = snprintf(dir, sizeof(dir), "%s/Library/Caches/Hokus", home);
    if (dn <= 0 || (size_t)dn >= sizeof(dir)) return -1;

    if (mkdir(dir, 0700) != 0 && errno != EEXIST) return -1;

    char lock_path[1088];
    int ln = snprintf(lock_path, sizeof(lock_path), "%s/instance.lock", dir);
    if (ln <= 0 || (size_t)ln >= sizeof(lock_path)) return -1;

    int fd = open(lock_path, O_CREAT | O_RDWR, 0600);
    if (fd < 0) return -1;
    if (flock(fd, LOCK_EX | LOCK_NB) != 0) {
        close(fd);
        return -2; // already running
    }
    g_lock_fd = fd;
    return 0;
}

void hokus_release_instance_lock(void) {
    if (g_lock_fd >= 0) {
        close(g_lock_fd);
        g_lock_fd = -1;
    }
}

// ============================================================================
// Durable atomic file write
// ============================================================================

static int mkdirs_parent(const char *path) {
    char tmp[1024];
    size_t len = strlen(path);
    if (len == 0 || len >= sizeof(tmp)) return -1;
    memcpy(tmp, path, len + 1);
    for (char *p = tmp + 1; *p; p++) {
        if (*p == '/') {
            *p = '\0';
            if (mkdir(tmp, 0755) != 0 && errno != EEXIST) return -1;
            *p = '/';
        }
    }
    return 0;
}

int32_t hokus_write_file_atomic(const char *path, const uint8_t *data, uint64_t len) {
    if (!path || (!data && len > 0)) return -1;
    if (mkdirs_parent(path) != 0) return -1;

    char tmpl[1088];
    int n = snprintf(tmpl, sizeof(tmpl), "%s.tmp.XXXXXX", path);
    if (n <= 0 || (size_t)n >= sizeof(tmpl)) return -1;

    int fd = mkstemp(tmpl);
    if (fd < 0) return -1;

    size_t remaining = (size_t)len;
    size_t offset = 0;
    while (remaining > 0) {
        ssize_t w = write(fd, data + offset, remaining);
        if (w < 0) {
            if (errno == EINTR) continue;
            close(fd);
            unlink(tmpl);
            return -1;
        }
        offset += (size_t)w;
        remaining -= (size_t)w;
    }

    if (fsync(fd) != 0) {
        close(fd);
        unlink(tmpl);
        return -1;
    }
    if (close(fd) != 0) {
        unlink(tmpl);
        return -1;
    }
    if (rename(tmpl, path) != 0) {
        unlink(tmpl);
        return -1;
    }

    // Best-effort directory fsync for metadata durability.
    const char *slash = strrchr(path, '/');
    if (slash) {
        char dir[1024];
        size_t dlen = (slash == path) ? 1 : (size_t)(slash - path);
        if (dlen < sizeof(dir)) {
            memcpy(dir, path, dlen);
            dir[dlen] = '\0';
            int dfd = open(dir, O_RDONLY);
            if (dfd >= 0) {
                (void)fsync(dfd);
                close(dfd);
            }
        }
    }
    return 0;
}

// ============================================================================
// Permissions
// ============================================================================

bool hokus_check_accessibility(void) {
    return AXIsProcessTrusted();
}

bool hokus_check_input_monitoring(void) {
    return IOHIDCheckAccess(kIOHIDRequestTypeListenEvent) == kIOHIDAccessTypeGranted;
}

static void open_url_str(const char *url_str) {
    @autoreleasepool {
        NSString *s = [NSString stringWithUTF8String:url_str];
        NSURL *u = [NSURL URLWithString:s];
        if (u) {
            [[NSWorkspace sharedWorkspace] openURL:u];
        }
    }
}

void hokus_open_accessibility(void) {
    open_url_str("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility");
}

void hokus_open_input_monitoring(void) {
    open_url_str("x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent");
}

// ============================================================================
// Activation policy, window chrome, alerts & dialogs
// ============================================================================

static atomic_bool g_minimized = false;
static id g_minimize_observer = nil;
static id g_launch_observer = nil;
static atomic_bool g_open_on_launch = false;

void hokus_observe_minimize(void) {
    if (g_minimize_observer) return;
    @autoreleasepool {
        g_minimize_observer = [[NSNotificationCenter defaultCenter]
            addObserverForName:NSWindowDidMiniaturizeNotification
                        object:nil
                         queue:nil
                    usingBlock:^(NSNotification * _Nonnull note) {
                        (void)note;
                        atomic_store(&g_minimized, true);
                    }];
    }
}

bool hokus_take_minimized(void) {
    return atomic_exchange(&g_minimized, false);
}

void hokus_set_accessory(bool accessory, const char *dock_icon_path) {
    dispatch_block_t work = ^{
        @autoreleasepool {
            NSApplication *app = [NSApplication sharedApplication];
            NSApplicationActivationPolicy policy = accessory
                ? NSApplicationActivationPolicyAccessory
                : NSApplicationActivationPolicyRegular;
            [app setActivationPolicy:policy];
            if (!accessory) {
                if (dock_icon_path && dock_icon_path[0]) {
                    NSString *p = [NSString stringWithUTF8String:dock_icon_path];
                    NSImage *icon = [[NSImage alloc] initWithContentsOfFile:p];
                    if (icon) {
                        [app setApplicationIconImage:icon];
                    }
                }
                [app activateIgnoringOtherApps:YES];
            }
        }
    };
    if ([NSThread isMainThread]) {
        work();
    } else {
        dispatch_async(dispatch_get_main_queue(), work);
    }
}

void hokus_configure_titlebar(void) {
    dispatch_block_t work = ^{
        @autoreleasepool {
            NSApplication *app = [NSApplication sharedApplication];
            for (NSWindow *window in app.windows) {
                if ((window.styleMask & NSWindowStyleMaskTitled) && window.isVisible) {
                    window.styleMask |= NSWindowStyleMaskFullSizeContentView;
                    window.titlebarAppearsTransparent = YES;
                    window.titleVisibility = NSWindowTitleHidden;
                    break;
                }
            }
        }
    };
    if ([NSThread isMainThread]) {
        work();
    } else {
        dispatch_async(dispatch_get_main_queue(), work);
    }
}

void hokus_app_pump(uint32_t wait_ms) {
    if (![NSThread isMainThread]) return;
    CFRunLoopRunInMode(kCFRunLoopDefaultMode, (CFTimeInterval)wait_ms / 1000.0, false);
}

void hokus_memory_pressure_relief(void) {
    (void)malloc_zone_pressure_relief(NULL, 0);
}

void hokus_show_error_alert(const char *title, const char *message) {
    @autoreleasepool {
        NSAlert *alert = [[NSAlert alloc] init];
        alert.alertStyle = NSAlertStyleCritical;
        alert.messageText = title ? [NSString stringWithUTF8String:title] : @"Hokus";
        alert.informativeText = message ? [NSString stringWithUTF8String:message] : @"";
        [alert runModal];
    }
}

int32_t hokus_pick_icon_file(char *out_buf, uint64_t out_cap) {
    if (!out_buf || out_cap == 0) return -1;
    out_buf[0] = '\0';
    @autoreleasepool {
        NSOpenPanel *panel = [NSOpenPanel openPanel];
        panel.canChooseFiles = YES;
        panel.canChooseDirectories = NO;
        panel.allowsMultipleSelection = NO;
        panel.title = @"Choose Menu Bar Icon";
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        panel.allowedFileTypes = @[@"png", @"ico"];
#pragma clang diagnostic pop
        if ([panel runModal] == NSModalResponseOK && panel.URL) {
            const char *path = panel.URL.path.UTF8String;
            if (!path) return -1;
            copy_cstr_to_buf(path, out_buf, out_cap);
            return 0;
        }
    }
    return 1; // cancelled
}

// ============================================================================
// Menu bar status item (NSStatusItem + NSMenu)
// ============================================================================

@interface HokusTrayTarget : NSObject
@property (nonatomic, assign) HokusTrayCallback callback;
- (void)toggleEnabled:(id)sender;
- (void)openSettings:(id)sender;
- (void)quitApp:(id)sender;
@end

static atomic_int g_pending_tray_action = 0;

@implementation HokusTrayTarget
- (void)emit:(int32_t)action {
    if (self.callback) {
        self.callback(action);
    } else {
        atomic_store(&g_pending_tray_action, action);
    }
}
- (void)toggleEnabled:(id)sender { (void)sender; [self emit:HOKUS_TRAY_TOGGLE_ENABLED]; }
- (void)openSettings:(id)sender  { (void)sender; [self emit:HOKUS_TRAY_OPEN_SETTINGS]; }
- (void)quitApp:(id)sender       { (void)sender; [self emit:HOKUS_TRAY_QUIT]; }
@end

static NSStatusItem *g_status_item = nil;
static NSMenuItem *g_enable_item = nil;
static HokusTrayTarget *g_tray_target = nil;

int32_t hokus_tray_take_action(void) {
    return atomic_exchange(&g_pending_tray_action, 0);
}

int32_t hokus_tray_init(bool enabled, HokusTrayCallback cb) {
    __block int32_t rc = 0;
    dispatch_block_t work = ^{
        @autoreleasepool {
            if (g_status_item) {
                hokus_tray_set_enabled(enabled);
                return;
            }
            g_tray_target = [[HokusTrayTarget alloc] init];
            g_tray_target.callback = cb;

            NSStatusBar *bar = [NSStatusBar systemStatusBar];
            g_status_item = [bar statusItemWithLength:NSVariableStatusItemLength];
            if (!g_status_item) {
                rc = -1;
                return;
            }
            g_status_item.button.toolTip = @"Hokus";

            NSMenu *menu = [[NSMenu alloc] initWithTitle:@"Hokus"];
            g_enable_item = [[NSMenuItem alloc] initWithTitle:@"Enable Hokus"
                                                       action:@selector(toggleEnabled:)
                                                keyEquivalent:@""];
            g_enable_item.target = g_tray_target;
            g_enable_item.state = enabled ? NSControlStateValueOn : NSControlStateValueOff;

            NSMenuItem *open_item = [[NSMenuItem alloc] initWithTitle:@"Open Hokus Settings..."
                                                               action:@selector(openSettings:)
                                                        keyEquivalent:@","];
            open_item.target = g_tray_target;

            NSMenuItem *quit_item = [[NSMenuItem alloc] initWithTitle:@"Quit Hokus"
                                                               action:@selector(quitApp:)
                                                        keyEquivalent:@"q"];
            quit_item.target = g_tray_target;

            [menu addItem:g_enable_item];
            [menu addItem:[NSMenuItem separatorItem]];
            [menu addItem:open_item];
            [menu addItem:[NSMenuItem separatorItem]];
            [menu addItem:quit_item];
            g_status_item.menu = menu;
        }
    };
    if ([NSThread isMainThread]) {
        work();
    } else {
        dispatch_sync(dispatch_get_main_queue(), work);
    }
    return rc;
}

void hokus_tray_set_enabled(bool enabled) {
    dispatch_block_t work = ^{
        if (g_enable_item) {
            g_enable_item.state = enabled ? NSControlStateValueOn : NSControlStateValueOff;
        }
    };
    if ([NSThread isMainThread]) {
        work();
    } else {
        dispatch_async(dispatch_get_main_queue(), work);
    }
}

int32_t hokus_tray_set_title(const char *title) {
    if (!title) return -1;
    NSString *s = [NSString stringWithUTF8String:title];
    if (!s) return -1;
    dispatch_block_t work = ^{
        @autoreleasepool {
            if (!g_status_item || !g_status_item.button) return;
            g_status_item.button.image = nil;
            g_status_item.button.title = s;
        }
    };
    if ([NSThread isMainThread]) work();
    else dispatch_async(dispatch_get_main_queue(), work);
    return 0;
}

static void apply_status_image(NSImage *img, bool is_template) {
    if (!g_status_item || !g_status_item.button || !img) return;
    [img setSize:NSMakeSize(18.0, 18.0)];
    [img setTemplate:is_template ? YES : NO];
    g_status_item.button.title = @"";
    g_status_item.button.image = img;
}

int32_t hokus_tray_set_sf_symbol(const char *name, bool is_template) {
    if (!name || !name[0]) return -1;
    @autoreleasepool {
        NSString *sym = [NSString stringWithUTF8String:name];
        if (!sym) return -1;
        NSImage *img = [NSImage imageWithSystemSymbolName:sym accessibilityDescription:@"Hokus"];
        if (!img) return -2; // unknown SF Symbol
        dispatch_block_t work = ^{
            apply_status_image(img, is_template);
        };
        if ([NSThread isMainThread]) work();
        else dispatch_async(dispatch_get_main_queue(), work);
    }
    return 0;
}

int32_t hokus_tray_set_image_file(const char *path, bool is_template) {
    if (!path || !path[0]) return -1;
    @autoreleasepool {
        NSString *p = [NSString stringWithUTF8String:path];
        if (!p) return -1;
        NSImage *img = [[NSImage alloc] initWithContentsOfFile:p];
        if (!img || !img.isValid) return -2;
        dispatch_block_t work = ^{
            apply_status_image(img, is_template);
        };
        if ([NSThread isMainThread]) work();
        else dispatch_async(dispatch_get_main_queue(), work);
    }
    return 0;
}

int32_t hokus_tray_set_rgba(const uint8_t *rgba, uint32_t width, uint32_t height, bool is_template) {
    if (!rgba || width == 0 || height == 0) return -1;
    size_t len = (size_t)width * (size_t)height * 4;
    NSData *copy = [NSData dataWithBytes:rgba length:len];
    dispatch_block_t work = ^{
        @autoreleasepool {
            unsigned char *planes[1] = { (unsigned char *)copy.bytes };
            NSBitmapImageRep *rep = [[NSBitmapImageRep alloc]
                initWithBitmapDataPlanes:planes
                              pixelsWide:(NSInteger)width
                              pixelsHigh:(NSInteger)height
                           bitsPerSample:8
                         samplesPerPixel:4
                                hasAlpha:YES
                                isPlanar:NO
                          colorSpaceName:NSDeviceRGBColorSpace
                             bytesPerRow:(NSInteger)width * 4
                            bitsPerPixel:32];
            if (!rep) return;
            NSImage *img = [[NSImage alloc] initWithSize:NSMakeSize(18.0, 18.0)];
            [img addRepresentation:rep];
            apply_status_image(img, is_template);
        }
    };
    if ([NSThread isMainThread]) work();
    else dispatch_async(dispatch_get_main_queue(), work);
    return 0;
}

void hokus_tray_destroy(void) {
    dispatch_block_t work = ^{
        @autoreleasepool {
            if (g_status_item) {
                [[NSStatusBar systemStatusBar] removeStatusItem:g_status_item];
                g_status_item = nil;
                g_enable_item = nil;
                g_tray_target = nil;
            }
        }
    };
    if ([NSThread isMainThread]) work();
    else dispatch_sync(dispatch_get_main_queue(), work);
}

// ============================================================================
// Autostart (SMAppService)
// ============================================================================

static bool legacy_agent_path(char *buf, size_t cap) {
    const char *home = getenv("HOME");
    if (!home || !home[0]) return false;
    int n = snprintf(buf, cap, "%s/Library/LaunchAgents/com.user.hokus.plist", home);
    return n > 0 && (size_t)n < cap;
}

bool hokus_has_legacy_agent(void) {
    char p[1088];
    if (!legacy_agent_path(p, sizeof(p))) return false;
    struct stat st;
    return stat(p, &st) == 0 && S_ISREG(st.st_mode);
}

void hokus_remove_legacy_agent(void) {
    char p[1088];
    if (legacy_agent_path(p, sizeof(p))) {
        (void)unlink(p);
    }
}

bool hokus_autostart_launched_at_login(void) {
    @autoreleasepool {
        NSAppleEventDescriptor *ev = [[NSAppleEventManager sharedAppleEventManager] currentAppleEvent];
        if (!ev) return false;
        NSAppleEventDescriptor *param = [ev paramDescriptorForKeyword:'prdt'];
        if (!param) return false;
        return param.enumCodeValue == 'lgit';
    }
}

void hokus_observe_launch(void) {
    if (g_launch_observer) return;
    @autoreleasepool {
        g_launch_observer = [[NSNotificationCenter defaultCenter]
            addObserverForName:NSApplicationDidFinishLaunchingNotification
                        object:nil
                         queue:nil
                    usingBlock:^(NSNotification * _Nonnull note) {
                        (void)note;
                        // When login startup is enabled, prefer staying in the
                        // menu bar even if macOS omits the login AppleEvent.
                        if (!hokus_autostart_launched_at_login() && !hokus_autostart_enabled()) {
                            atomic_store(&g_open_on_launch, true);
                        }
                    }];
    }
}

bool hokus_take_open_on_launch(void) {
    return atomic_exchange(&g_open_on_launch, false);
}

bool hokus_autostart_enabled(void) {
    if (@available(macOS 13.0, *)) {
        return SMAppService.mainAppService.status == SMAppServiceStatusEnabled;
    }
    return false;
}

int32_t hokus_autostart_set(bool enable, bool interactive, char *err_buf, uint64_t err_cap) {
    if (err_buf && err_cap > 0) err_buf[0] = '\0';
    if (@available(macOS 13.0, *)) {
        @autoreleasepool {
            SMAppService *svc = SMAppService.mainAppService;
            SMAppServiceStatus prev = svc.status;
            NSError *err = nil;
            if (enable && (prev == SMAppServiceStatusNotRegistered || prev == SMAppServiceStatusNotFound)) {
                if (![svc registerAndReturnError:&err]) {
                    copy_cstr_to_buf(err.localizedDescription.UTF8String, err_buf, err_cap);
                    return -1;
                }
            } else if (!enable && (prev == SMAppServiceStatusEnabled || prev == SMAppServiceStatusRequiresApproval)) {
                if (![svc unregisterAndReturnError:&err]) {
                    copy_cstr_to_buf(err.localizedDescription.UTF8String, err_buf, err_cap);
                    return -1;
                }
            }
            SMAppServiceStatus cur = svc.status;
            if (enable && cur == SMAppServiceStatusRequiresApproval && interactive) {
                [SMAppService openSystemSettingsLoginItems];
            }
            if ((enable && cur == SMAppServiceStatusEnabled) ||
                (!enable && cur == SMAppServiceStatusNotRegistered)) {
                hokus_remove_legacy_agent();
                return 0;
            }
            if (cur == SMAppServiceStatusRequiresApproval) {
                copy_cstr_to_buf("Allow Hokus in System Settings → General → Login Items & Extensions.", err_buf, err_cap);
                return -2;
            }
            if (cur == SMAppServiceStatusNotFound) {
                copy_cstr_to_buf("macOS couldn't find Hokus in Login Items. Move Hokus.app to /Applications.", err_buf, err_cap);
                return -3;
            }
            copy_cstr_to_buf("macOS did not confirm the login item change.", err_buf, err_cap);
            return -4;
        }
    }
    copy_cstr_to_buf("Open at Login requires macOS 13 or later.", err_buf, err_cap);
    return -5;
}

// ============================================================================
// Watchdog (IOHIDManager + NSWorkspace wake + self-pipe signals)
// ============================================================================

static atomic_bool g_watchdog_pending = false;
static atomic_bool g_watchdog_stop = false;
static atomic_bool g_terminated = false;
static int g_sig_pipe[2] = { -1, -1 };

static pthread_t g_watchdog_thread;
static bool g_watchdog_started = false;
static CFRunLoopRef g_watchdog_rl = NULL;
static pthread_mutex_t g_watchdog_mu = PTHREAD_MUTEX_INITIALIZER;
static id g_wake_observer = nil;
static id g_term_observer = nil;

static void signal_handler(int sig) {
    (void)sig;
    atomic_store_explicit(&g_terminated, true, memory_order_relaxed);
    if (g_sig_pipe[1] >= 0) {
        uint8_t b = 1;
        ssize_t r = write(g_sig_pipe[1], &b, 1);
        (void)r;
    }
}

void hokus_signals_install(void) {
    if (g_sig_pipe[0] < 0) {
        if (pipe(g_sig_pipe) == 0) {
            fcntl(g_sig_pipe[0], F_SETFL, O_NONBLOCK);
            fcntl(g_sig_pipe[1], F_SETFL, O_NONBLOCK);
        }
    }
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = signal_handler;
    sigemptyset(&sa.sa_mask);
    sigaction(SIGTERM, &sa, NULL);
    sigaction(SIGINT,  &sa, NULL);
    sigaction(SIGHUP,  &sa, NULL);
}

int32_t hokus_signals_fd(void) {
    return g_sig_pipe[0];
}

bool hokus_signals_take_terminated(void) {
    if (g_sig_pipe[0] >= 0) {
        uint8_t buf[64];
        while (read(g_sig_pipe[0], buf, sizeof(buf)) > 0) {}
    }
    return atomic_load_explicit(&g_terminated, memory_order_relaxed);
}

bool hokus_watchdog_take_pending(void) {
    return atomic_exchange(&g_watchdog_pending, false);
}

static void on_hid_device(void *ctx, IOReturn res, void *sender, IOHIDDeviceRef dev) {
    (void)ctx; (void)res; (void)sender;
    if (IOHIDDeviceConformsTo(dev, kHIDPage_GenericDesktop, kHIDUsage_GD_Keyboard)) {
        atomic_store(&g_watchdog_pending, true);
    }
}

static void *watchdog_thread_main(void *arg) {
    (void)arg;
    pthread_setname_np("hokus-hid-watchdog");
    IOHIDManagerRef mgr = IOHIDManagerCreate(kCFAllocatorDefault, kIOHIDOptionsTypeNone);
    if (!mgr) return NULL;
    IOHIDManagerSetDeviceMatching(mgr, NULL);
    IOHIDManagerRegisterDeviceMatchingCallback(mgr, on_hid_device, NULL);
    IOHIDManagerRegisterDeviceRemovalCallback(mgr, on_hid_device, NULL);
    CFRunLoopRef rl = CFRunLoopGetCurrent();
    pthread_mutex_lock(&g_watchdog_mu);
    g_watchdog_rl = (CFRunLoopRef)CFRetain(rl);
    pthread_mutex_unlock(&g_watchdog_mu);

    IOHIDManagerScheduleWithRunLoop(mgr, rl, kCFRunLoopDefaultMode);
    if (IOHIDManagerOpen(mgr, kIOHIDOptionsTypeNone) == kIOReturnSuccess) {
        while (!atomic_load(&g_watchdog_stop)) {
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.5, false);
        }
    }
    IOHIDManagerUnscheduleFromRunLoop(mgr, rl, kCFRunLoopDefaultMode);
    IOHIDManagerClose(mgr, kIOHIDOptionsTypeNone);
    CFRelease(mgr);

    pthread_mutex_lock(&g_watchdog_mu);
    CFRelease(g_watchdog_rl);
    g_watchdog_rl = NULL;
    pthread_mutex_unlock(&g_watchdog_mu);
    return NULL;
}

int32_t hokus_watchdog_start(void) {
    if (g_watchdog_started) return 0;
    atomic_store(&g_watchdog_stop, false);
    @autoreleasepool {
        if (!g_wake_observer) {
            g_wake_observer = [[NSWorkspace sharedWorkspace].notificationCenter
                addObserverForName:NSWorkspaceDidWakeNotification
                            object:nil
                             queue:nil
                        usingBlock:^(NSNotification * _Nonnull note) {
                            (void)note;
                            atomic_store(&g_watchdog_pending, true);
                        }];
        }
        if (!g_term_observer) {
            g_term_observer = [[NSNotificationCenter defaultCenter]
                addObserverForName:NSApplicationWillTerminateNotification
                            object:nil
                             queue:nil
                        usingBlock:^(NSNotification * _Nonnull note) {
                            (void)note;
                            atomic_store(&g_terminated, true);
                        }];
        }
    }
    if (pthread_create(&g_watchdog_thread, NULL, watchdog_thread_main, NULL) != 0) {
        return -1;
    }
    g_watchdog_started = true;
    return 0;
}

void hokus_watchdog_stop(void) {
    atomic_store(&g_watchdog_stop, true);
    pthread_mutex_lock(&g_watchdog_mu);
    if (g_watchdog_rl) CFRunLoopStop(g_watchdog_rl);
    pthread_mutex_unlock(&g_watchdog_mu);
    if (g_watchdog_started) {
        pthread_join(g_watchdog_thread, NULL);
        g_watchdog_started = false;
    }
    @autoreleasepool {
        if (g_wake_observer) {
            [[NSWorkspace sharedWorkspace].notificationCenter removeObserver:g_wake_observer];
            g_wake_observer = nil;
        }
        if (g_term_observer) {
            [[NSNotificationCenter defaultCenter] removeObserver:g_term_observer];
            g_term_observer = nil;
        }
        if (g_minimize_observer) {
            [[NSNotificationCenter defaultCenter] removeObserver:g_minimize_observer];
            g_minimize_observer = nil;
        }
        if (g_launch_observer) {
            [[NSNotificationCenter defaultCenter] removeObserver:g_launch_observer];
            g_launch_observer = nil;
        }
    }
}

// ============================================================================
// Pure C chord transition engine (mirrors src/chord_engine.blood & used as C baseline)
// ============================================================================

typedef struct {
    int32_t  trigger; // -1 = disabled
    uint64_t chord;
    bool     held;
    uint64_t sent;
} HokusCKeys;

static HokusCKeys g_keys = { .trigger = -1, .chord = 0, .held = false, .sent = 0 };
static pthread_mutex_t g_keys_mu = PTHREAD_MUTEX_INITIALIZER;

static bool modifier_masks_c(uint16_t key, uint64_t *generic, uint64_t *side, uint64_t *other) {
    switch (key) {
        case 0x36: *generic = kFlagCommand;   *side = 0x10;   *other = 0x08;   return true;
        case 0x37: *generic = kFlagCommand;   *side = 0x08;   *other = 0x10;   return true;
        case 0x38: *generic = kFlagShift;     *side = 0x02;   *other = 0x04;   return true;
        case 0x3c: *generic = kFlagShift;     *side = 0x04;   *other = 0x02;   return true;
        case 0x3a: *generic = kFlagAlternate; *side = 0x20;   *other = 0x40;   return true;
        case 0x3d: *generic = kFlagAlternate; *side = 0x40;   *other = 0x20;   return true;
        case 0x3b: *generic = kFlagControl;   *side = 0x01;   *other = 0x2000; return true;
        case 0x3e: *generic = kFlagControl;   *side = 0x2000; *other = 0x01;   return true;
        default: return false;
    }
}

static bool modifier_down_c(uint16_t key, uint64_t flags) {
    uint64_t generic = 0, side = 0, other = 0;
    if (!modifier_masks_c(key, &generic, &side, &other)) {
        return key == 0x3f && (flags & kFlagFn) != 0;
    }
    return (flags & generic) != 0 && ((flags & (side | other)) != other);
}

static uint64_t without_trigger_c(const HokusCKeys *k, uint64_t flags) {
    if (k->trigger == 0x3f || k->trigger == 0x4f) {
        flags &= ~kFlagFn;
    } else if (k->trigger >= 0) {
        uint64_t generic = 0, side = 0, other = 0;
        if (modifier_masks_c((uint16_t)k->trigger, &generic, &side, &other)) {
            flags &= ~side;
            if ((flags & other) == 0) flags &= ~generic;
        }
    }
    return flags;
}

static uint32_t build_transition_c(HokusCKeys *k, uint64_t flags, HokusSynthEvent out[5]) {
    static const struct { uint16_t code; uint64_t mask; } mods[5] = {
        { 0x3b, kFlagControl },
        { 0x3a, kFlagAlternate },
        { 0x37, kFlagCommand },
        { 0x38, kFlagShift },
        { 0x3f, kFlagFn },
    };
    flags = without_trigger_c(k, flags);
    uint64_t current = flags | k->sent;
    uint32_t count = 0;
    for (int i = 0; i < 5; i++) {
        int idx = k->held ? i : (4 - i);
        uint16_t code = mods[idx].code;
        uint64_t mask = mods[idx].mask;
        if (k->held) {
            if ((current & mask) != 0 || (k->chord & mask) == 0) continue;
        } else {
            if ((k->sent & mask) == 0) continue;
            if ((flags & mask) != 0) {
                k->sent &= ~mask;
                continue;
            }
        }
        if (k->held) {
            k->sent |= mask;
            current |= mask;
        } else {
            k->sent &= ~mask;
            if ((flags & mask) == 0) current &= ~mask;
        }
        out[count].keycode = code;
        out[count].key_down = k->held ? 1 : 0;
        out[count].flags = current;
        count++;
    }
    return count;
}

void hokus_c_chord_reset(int32_t trigger_keycode, uint64_t chord_flags) {
    g_keys.trigger = trigger_keycode;
    g_keys.chord = chord_flags;
    g_keys.held = false;
    g_keys.sent = 0;
}

int32_t hokus_c_chord_handle(
    uint16_t keycode,
    uint32_t kind,
    uint64_t flags,
    uint64_t *out_flags,
    HokusSynthEvent *out_events,
    uint32_t *out_count
) {
    *out_count = 0;
    if (g_keys.trigger >= 0 && (uint16_t)g_keys.trigger == keycode) {
        bool was_held = g_keys.held;
        if (kind == HOKUS_EVT_KEY_DOWN) {
            g_keys.held = true;
        } else if (kind == HOKUS_EVT_FLAGS_CHANGED) {
            g_keys.held = modifier_down_c(keycode, flags);
        } else {
            g_keys.held = false;
        }
        if (was_held != g_keys.held) {
            *out_count = build_transition_c(&g_keys, flags, out_events);
        }
        return HOKUS_TAP_DROP;
    }
    if (!g_keys.held) {
        *out_flags = flags;
        return HOKUS_TAP_KEEP;
    }
    uint64_t updated = without_trigger_c(&g_keys, flags) | g_keys.chord;
    *out_flags = updated;
    return (updated != flags) ? HOKUS_TAP_KEEP_FLAGS : HOKUS_TAP_KEEP;
}

// ============================================================================
// CGEventTap thread (posts events AFTER releasing mutex!)
// ============================================================================

static atomic_bool g_tap_ready = false;
static atomic_bool g_tap_stop = false;
static _Atomic(HokusTapCallback) g_tap_cb = NULL;
static pthread_t g_tap_thread;
static bool g_tap_started = false;
static CFRunLoopRef g_tap_rl = NULL;
static pthread_mutex_t g_tap_rl_mu = PTHREAD_MUTEX_INITIALIZER;

static void post_synth_events(CGEventTapProxy proxy, const HokusSynthEvent *events, uint32_t count) {
    if (count == 0) return;
    CGEventSourceRef src = CGEventSourceCreate(kCGEventSourceStatePrivate);
    if (!src) return;
    for (uint32_t i = 0; i < count; i++) {
        CGEventRef ev = CGEventCreateKeyboardEvent(src, (CGKeyCode)events[i].keycode, events[i].key_down != 0);
        if (!ev) continue;
        CGEventSetType(ev, kCGEventFlagsChanged);
        CGEventSetFlags(ev, (CGEventFlags)events[i].flags);
        if (proxy) {
            CGEventTapPostEvent(proxy, ev);
        } else {
            CGEventPost(kCGSessionEventTap, ev);
        }
        CFRelease(ev);
    }
    CFRelease(src);
}

static uint32_t release_locked(HokusSynthEvent out[5]) {
    g_keys.held = false;
    if (g_keys.sent == 0) return 0;
    uint64_t physical = (uint64_t)CGEventSourceFlagsState(kCGEventSourceStateHIDSystemState);
    return build_transition_c(&g_keys, physical, out);
}

static CGEventRef event_tap_callback(CGEventTapProxy proxy, CGEventType type, CGEventRef event, void *refcon) {
    (void)refcon;
    if (type == kCGEventTapDisabledByTimeout || type == kCGEventTapDisabledByUserInput) {
        atomic_store(&g_tap_ready, false);
        HokusSynthEvent release_events[5];
        uint32_t release_count = 0;
        pthread_mutex_lock(&g_keys_mu);
        release_count = release_locked(release_events);
        pthread_mutex_unlock(&g_keys_mu);
        post_synth_events(NULL, release_events, release_count);
        CFRunLoopStop(CFRunLoopGetCurrent());
        return event;
    }

    uint16_t keycode = (uint16_t)CGEventGetIntegerValueField(event, kCGKeyboardEventKeycode);
    uint64_t flags = (uint64_t)CGEventGetFlags(event);
    uint64_t out_flags = flags;
    HokusSynthEvent synth[5];
    uint32_t synth_count = 0;
    int32_t action = HOKUS_TAP_KEEP;

    HokusTapCallback cb = atomic_load_explicit(&g_tap_cb, memory_order_relaxed);
    pthread_mutex_lock(&g_keys_mu);
    if (cb) {
        action = cb(keycode, (uint32_t)type, flags, &out_flags, synth, &synth_count);
    } else {
        action = hokus_c_chord_handle(keycode, (uint32_t)type, flags, &out_flags, synth, &synth_count);
    }
    pthread_mutex_unlock(&g_keys_mu);

    // Post synthesized modifier events AFTER dropping the lock.
    if (synth_count > 0) {
        post_synth_events(proxy, synth, synth_count);
    }
    if (action == HOKUS_TAP_DROP) {
        return NULL;
    }
    if (action == HOKUS_TAP_KEEP_FLAGS && out_flags != flags) {
        CGEventSetFlags(event, (CGEventFlags)out_flags);
    }
    return event;
}

static void *tap_thread_main(void *arg) {
    (void)arg;
    pthread_setname_np("hokus-event-tap");
    bool warned = false;
    CFMachPortRef port = NULL;
    CGEventMask mask = CGEventMaskBit(kCGEventKeyDown) |
                       CGEventMaskBit(kCGEventKeyUp) |
                       CGEventMaskBit(kCGEventFlagsChanged);

    while (!atomic_load(&g_tap_stop)) {
        port = CGEventTapCreate(
            kCGHIDEventTap,
            kCGHeadInsertEventTap,
            kCGEventTapOptionDefault,
            mask,
            event_tap_callback,
            NULL
        );
        if (port) break;
        if (!warned) {
            fprintf(stderr, "Hokus could not create CGEventTap; waiting for Input Monitoring and Accessibility permission.\n");
            warned = true;
        }
        for (int i = 0; i < 20 && !atomic_load(&g_tap_stop); i++) {
            usleep(100000);
        }
    }
    if (!port) return NULL;

    CFRunLoopSourceRef source = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, port, 0);
    CFRunLoopRef rl = CFRunLoopGetCurrent();
    pthread_mutex_lock(&g_tap_rl_mu);
    g_tap_rl = (CFRunLoopRef)CFRetain(rl);
    pthread_mutex_unlock(&g_tap_rl_mu);

    CFRunLoopAddSource(rl, source, kCFRunLoopCommonModes);
    while (!atomic_load(&g_tap_stop)) {
        CGEventTapEnable(port, true);
        atomic_store(&g_tap_ready, true);
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.5, false);
    }

    atomic_store(&g_tap_ready, false);
    CGEventTapEnable(port, false);
    CFRunLoopRemoveSource(rl, source, kCFRunLoopCommonModes);
    CFRelease(source);
    CFMachPortInvalidate(port);
    CFRelease(port);

    pthread_mutex_lock(&g_tap_rl_mu);
    CFRelease(g_tap_rl);
    g_tap_rl = NULL;
    pthread_mutex_unlock(&g_tap_rl_mu);
    return NULL;
}

void hokus_event_tap_set_callback(HokusTapCallback cb) {
    atomic_store_explicit(&g_tap_cb, cb, memory_order_release);
}

void hokus_event_tap_configure(int32_t trigger_keycode, uint64_t chord_flags) {
    HokusSynthEvent release_events[5];
    uint32_t release_count = 0;
    pthread_mutex_lock(&g_keys_mu);
    if (g_keys.trigger != trigger_keycode || g_keys.chord != chord_flags) {
        release_count = release_locked(release_events);
    }
    g_keys.trigger = trigger_keycode;
    g_keys.chord = chord_flags;
    pthread_mutex_unlock(&g_keys_mu);
    post_synth_events(NULL, release_events, release_count);
}

bool hokus_event_tap_ready(void) {
    return atomic_load_explicit(&g_tap_ready, memory_order_relaxed);
}

int32_t hokus_event_tap_start(void) {
    if (g_tap_started) return 0;
    atomic_store(&g_tap_stop, false);
    if (pthread_create(&g_tap_thread, NULL, tap_thread_main, NULL) != 0) {
        return -1;
    }
    g_tap_started = true;
    return 0;
}

void hokus_event_tap_stop(void) {
    atomic_store(&g_tap_stop, true);
    pthread_mutex_lock(&g_tap_rl_mu);
    if (g_tap_rl) CFRunLoopStop(g_tap_rl);
    pthread_mutex_unlock(&g_tap_rl_mu);
    if (g_tap_started) {
        pthread_join(g_tap_thread, NULL);
        g_tap_started = false;
    }
    HokusSynthEvent release_events[5];
    uint32_t release_count = 0;
    pthread_mutex_lock(&g_keys_mu);
    release_count = release_locked(release_events);
    g_keys.trigger = -1;
    g_keys.chord = 0;
    pthread_mutex_unlock(&g_keys_mu);
    post_synth_events(NULL, release_events, release_count);
}
