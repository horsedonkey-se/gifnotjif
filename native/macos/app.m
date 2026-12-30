#import "picker.h"
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <signal.h>

typedef struct App App;
extern const char *begin_capture(const App *);
extern void finish_capture(const App *, bool save);
extern void cancel_encoding(const App *);

static void alert(NSString *message) {
    NSAlert *dialog = [NSAlert new];
    dialog.messageText = @"gifnotjif";
    dialog.informativeText = message;
    [NSApp activateIgnoringOtherApps:YES];
    [dialog runModal];
}

static BOOL copyGIF(NSURL *url, NSPasteboard *board) {
    NSData *data = [NSData dataWithContentsOfURL:url];
    if (!data.length) return NO;
    NSPasteboardItem *item = [NSPasteboardItem new];
    [item setString:url.absoluteString forType:NSPasteboardTypeFileURL];
    [item setData:data forType:@"com.compuserve.gif"];
    [item setString:url.path forType:NSPasteboardTypeString];
    [board clearContents];
    return [board writeObjects:@[item]];
}

typedef NS_ENUM(NSInteger, Phase) { Idle, Selecting, Starting, Recording, Stopping, Encoding };

API_AVAILABLE(macos(15.0))
@interface Recorder : NSObject <NSApplicationDelegate, SCStreamDelegate, SCRecordingOutputDelegate>
@property(nonatomic) const App *app;
@property(nonatomic, strong) NSString *root, *shortcut;
@property(nonatomic) uint32_t fps;
@property(nonatomic) BOOL mouse;
@property(nonatomic) uint64_t maxSecs, minMB;
@property(nonatomic, strong) NSStatusItem *status;
@property(nonatomic, strong) NSImage *icon;
@property(nonatomic, strong) NSMenu *menu;
@property(nonatomic, strong) NSMenuItem *toggleItem, *lastItem;
@property(nonatomic, strong) NSURL *last;
@property(nonatomic, strong) Picker *picker;
@property(nonatomic, strong) SCStream *stream;
@property(nonatomic, strong) SCRecordingOutput *output;
@property(nonatomic, strong) NSTimer *timer;
@property(nonatomic) NSTimeInterval started;
@property(nonatomic) Phase phase;
@property(nonatomic) BOOL discarded, quitting;
@end

@implementation Recorder
- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    _status = [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
    _status.button.imagePosition = NSImageOnly;
    _status.button.target = self;
    _status.button.action = @selector(statusClick:);
    [_status.button sendActionOn:NSEventMaskLeftMouseUp | NSEventMaskRightMouseUp];
    _icon = [NSBundle.mainBundle imageForResource:@"tray"] ?:
        [NSImage imageWithSystemSymbolName:@"record.circle" accessibilityDescription:@"gifnotjif"];
    _icon.template = YES;
    _icon.size = NSMakeSize(16, 16);
    _icon.accessibilityDescription = @"gifnotjif";
    NSMenu *menu = [NSMenu new];
    menu.autoenablesItems = NO;
    _toggleItem = [menu addItemWithTitle:@"" action:@selector(toggle) keyEquivalent:@""];
    [menu addItem:NSMenuItem.separatorItem];
    _lastItem = [menu addItemWithTitle:@"Open last recording" action:@selector(openLast) keyEquivalent:@""];
    _lastItem.enabled = NO;
    [menu addItemWithTitle:@"Open recordings folder" action:@selector(openFolder) keyEquivalent:@""];
    [menu addItemWithTitle:@"Edit settings…" action:@selector(editSettings) keyEquivalent:@""];
    [menu addItem:NSMenuItem.separatorItem];
    [menu addItemWithTitle:@"Quit gifnotjif" action:@selector(quit) keyEquivalent:@""];
    for (NSMenuItem *item in menu.itemArray) item.target = self;
    _menu = menu;
    [self update:Idle];
}

- (void)statusClick:(NSStatusBarButton *)button {
    NSEvent *event = NSApp.currentEvent;
    if (event.type == NSEventTypeRightMouseUp || (event.modifierFlags & NSEventModifierFlagControl)) {
        [self showMenu:button];
    } else {
        [self toggle];
    }
}

- (void)showMenu:(NSStatusBarButton *)button {
    [button highlight:YES];
    NSPoint origin = NSMakePoint(0, button.isFlipped ? NSHeight(button.bounds) : 0);
    [_menu popUpMenuPositioningItem:nil atLocation:origin inView:button];
    [button highlight:NO];
}

- (void)update:(Phase)phase {
    _phase = phase;
    NSString *title = @[@"Record a region", @"Cancel selection", @"Starting…",
                        @"Stop recording", @"Stopping…", @"Encoding…"][phase];
    _toggleItem.title = [NSString stringWithFormat:@"%@    %@", title, _shortcut];
    _toggleItem.enabled = phase == Idle || phase == Selecting;
    // ScreenCaptureKit supplies the menu bar stop control while recording.
    _status.visible = phase != Recording && phase != Stopping;
    _status.button.toolTip = [NSString stringWithFormat:@"gifnotjif — %@ · Right-click for menu",
                              _toggleItem.title];
    _status.button.image = phase == Encoding
        ? [NSImage imageWithSystemSymbolName:@"ellipsis.circle" accessibilityDescription:@"Encoding GIF"]
        : _icon;
}

- (void)openLast { [NSWorkspace.sharedWorkspace openURL:_last]; }
- (void)openFolder {
    [NSWorkspace.sharedWorkspace openURL:[NSURL fileURLWithPath:
        [_root stringByAppendingPathComponent:@"recordings"] isDirectory:YES]];
}
- (void)editSettings {
    [NSWorkspace.sharedWorkspace openURL:[NSURL fileURLWithPath:
        [_root stringByAppendingPathComponent:@"settings.json"]]];
}

- (BOOL)lowDisk {
    if (!_minMB) return NO;
    NSDictionary *attrs = [NSFileManager.defaultManager attributesOfFileSystemForPath:_root error:nil];
    return attrs && [attrs[NSFileSystemFreeSize] unsignedLongLongValue] / (1024 * 1024) < _minMB;
}

- (void)toggle {
    if (_phase == Recording) {
        [self stop];
    } else if (_phase == Selecting) {
        [_picker close];
        [self update:Idle];
    } else if (_phase == Idle) {
        if (!CGPreflightScreenCaptureAccess() && !CGRequestScreenCaptureAccess()) {
            alert(@"Allow gifnotjif in System Settings → Privacy & Security → Screen & System Audio Recording, then quit and reopen gifnotjif.");
            return;
        }
        [self update:Selecting];
        _picker = [Picker new];
        __weak Recorder *weakSelf = self;
        [_picker show:^(CGDirectDisplayID display, CGRect rect, CGFloat scale) {
            Recorder *owner = weakSelf;
            [owner.picker close];
            if (!display) {
                [owner update:Idle];
                return;
            }
            [owner start:display rect:rect scale:scale];
        }];
    }
}

- (void)applicationDidChangeScreenParameters:(NSNotification *)notification {
    if (_phase == Selecting || _phase == Recording) [self toggle];
}

- (void)start:(CGDirectDisplayID)displayID rect:(CGRect)rect scale:(CGFloat)scale {
    [self update:Starting];
    _discarded = NO;
    [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:YES
        completionHandler:^(SCShareableContent *content, NSError *error) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (self.phase != Starting) return;
            for (SCDisplay *display in content.displays) {
                if (display.displayID == displayID) {
                    [self capture:display rect:rect scale:scale];
                    return;
                }
            }
            [self complete:error.localizedDescription ?: @"The selected display is no longer available."];
        });
    }];
}

- (void)capture:(SCDisplay *)display rect:(CGRect)rect scale:(CGFloat)scale {
    if ([self lowDisk]) {
        [self complete:@"Not enough free disk space to start recording."];
        return;
    }
    const char *path = begin_capture(_app);
    if (!path) {
        [self update:Idle];
        return;
    }
    SCContentFilter *filter = [[SCContentFilter alloc] initWithDisplay:display excludingWindows:@[]];
    SCStreamConfiguration *config = [SCStreamConfiguration new];
    config.sourceRect = rect;
    config.width = (size_t)(rect.size.width * scale) & ~(size_t)1;
    config.height = (size_t)(rect.size.height * scale) & ~(size_t)1;
    config.minimumFrameInterval = CMTimeMake(1, (int32_t)_fps);
    config.showsCursor = _mouse;
    config.capturesAudio = NO;
    _stream = [[SCStream alloc] initWithFilter:filter configuration:config delegate:self];
    SCRecordingOutputConfiguration *file = [SCRecordingOutputConfiguration new];
    file.outputURL = [NSURL fileURLWithPath:@(path)];
    _output = [[SCRecordingOutput alloc] initWithConfiguration:file delegate:self];
    NSError *error = nil;
    if (![_stream addRecordingOutput:_output error:&error]) {
        [self complete:error.localizedDescription ?: @"Could not open the recording file."];
        return;
    }
    SCStream *stream = _stream;
    [stream startCaptureWithCompletionHandler:^(NSError *failure) {
        if (failure) dispatch_async(dispatch_get_main_queue(), ^{
            if (stream == self.stream) [self complete:failure.localizedDescription];
        });
    }];
}

- (void)recordingOutputDidStartRecording:(SCRecordingOutput *)output {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (output != self.output || self.phase != Starting) return;
        [self update:Recording];
        if (self.discarded) { [self stop]; return; }
        self.started = NSProcessInfo.processInfo.systemUptime;
        self.timer = [NSTimer timerWithTimeInterval:1 repeats:YES block:^(__unused NSTimer *timer) {
            NSInteger seconds = NSProcessInfo.processInfo.systemUptime - self.started;
            if ((self.maxSecs && (uint64_t)seconds >= self.maxSecs) || [self lowDisk]) [self stop];
        }];
        [NSRunLoop.mainRunLoop addTimer:self.timer forMode:NSRunLoopCommonModes];
    });
}

- (void)discard {
    if (_phase == Starting || _phase == Recording) _discarded = YES;
    if (_phase == Recording) [self stop];
}

- (void)stop {
    [_timer invalidate];
    [self update:Stopping];
    SCStream *stream = _stream;
    [stream stopCaptureWithCompletionHandler:^(NSError *error) {
        if (error) dispatch_async(dispatch_get_main_queue(), ^{
            if (stream == self.stream) [self complete:error.localizedDescription];
        });
    }];
}

- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    // The system Stop button also finishes the file. Wait for the output delegate.
    if (error.code == SCStreamErrorUserStopped) return;
    dispatch_async(dispatch_get_main_queue(), ^{
        if (stream == self.stream) [self complete:error.localizedDescription];
    });
}

- (void)recordingOutput:(SCRecordingOutput *)output didFailWithError:(NSError *)error {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (output == self.output) [self complete:error.localizedDescription];
    });
}

- (void)recordingOutputDidFinishRecording:(SCRecordingOutput *)output {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (output == self.output) [self complete:nil];
    });
}

- (void)complete:(NSString *)failure {
    [_timer invalidate];
    _timer = nil;
    if (failure && _stream) [_stream stopCaptureWithCompletionHandler:nil];
    _stream = nil;
    _output = nil;
    BOOL save = !_discarded && !failure;
    [self update:save ? Encoding : Idle];
    finish_capture(_app, save);
    if (_quitting) [NSApp terminate:nil];
    if (failure && !_discarded) alert(failure);
}

- (void)result:(NSString *)message success:(BOOL)success {
    [self update:Idle];
    if (_quitting) { [NSApp terminate:nil]; return; }
    if (!success) { alert(message); return; }
    _last = [NSURL fileURLWithPath:message];
    _lastItem.enabled = YES;
    if (copyGIF(_last, NSPasteboard.generalPasteboard)) {
        _status.button.toolTip = @"gifnotjif — GIF copied to clipboard";
        _status.button.image = [NSImage imageWithSystemSymbolName:@"checkmark.circle"
                                           accessibilityDescription:@"GIF copied to clipboard"];
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
            if (self.phase == Idle) [self update:Idle];
        });
    } else {
        alert([@"Clipboard copy failed. The GIF is saved at " stringByAppendingString:message]);
    }
}

- (void)quit {
    _quitting = YES;
    _discarded = YES;
    if (_phase == Encoding) cancel_encoding(_app);
    else if (_phase == Recording) [self stop];
    else if (_phase == Idle || _phase == Selecting || !_stream) [NSApp terminate:nil];
}
@end

void mac_init(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
    }
}

void mac_error(const char *error) {
    @autoreleasepool { alert(@(error)); }
}

bool mac_process_absent(uint32_t pid) {
    return pid <= INT_MAX && kill((pid_t)pid, 0) == -1 && errno == ESRCH;
}

void mac_key(bool discard) {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (@available(macOS 15.0, *)) {
            Recorder *recorder = (Recorder *)NSApp.delegate;
            if (discard) [recorder discard]; else [recorder toggle];
        }
    });
}

void mac_result(const char *message, bool success) {
    @autoreleasepool {
        NSString *text = @(message);
        dispatch_async(dispatch_get_main_queue(), ^{
            if (@available(macOS 15.0, *)) [(Recorder *)NSApp.delegate result:text success:success];
        });
    }
}

void mac_run(const App *app, const char *root, const char *shortcut, uint32_t fps,
             bool mouse, uint64_t maxSecs, uint64_t minMB) {
    @autoreleasepool {
        if (@available(macOS 15.0, *)) {
            __attribute__((objc_precise_lifetime)) Recorder *recorder = [Recorder new];
            recorder.app = app;
            recorder.root = @(root);
            recorder.shortcut = @(shortcut);
            recorder.fps = fps;
            recorder.mouse = mouse;
            recorder.maxSecs = maxSecs;
            recorder.minMB = minMB;
            NSApp.delegate = recorder;
            [NSApp run];
        } else {
            alert(@"ScreenCaptureKit recording output requires macOS 15 or later.");
        }
    }
}
