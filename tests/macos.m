#import "app.m"
#import "picker.m"
#import <ImageIO/ImageIO.h>
#include <assert.h>

const char *begin_capture(const App *app) { abort(); }
void finish_capture(const App *app, bool save) { abort(); }
void cancel_encoding(const App *app) { abort(); }

// Exercise the status button without opening a picker or taking screen access.
@interface TestApplication : NSApplication
@property(nonatomic, strong) NSEvent *click;
@end
@implementation TestApplication
- (NSEvent *)currentEvent { return _click ?: super.currentEvent; }
@end

@interface TestRecorder : Recorder
@property(nonatomic) NSInteger toggles, menus;
@end
@implementation TestRecorder
- (void)toggle { _toggles++; }
- (void)showMenu:(NSStatusBarButton *)button { _menus++; }
@end

static void click(TestRecorder *recorder, NSEventType type, NSEventModifierFlags flags) {
    NSStatusBarButton *button = recorder.status.button;
    TestApplication *app = (TestApplication *)NSApp;
    app.click = [NSEvent mouseEventWithType:type location:NSZeroPoint modifierFlags:flags
        timestamp:0 windowNumber:button.window.windowNumber context:nil
        eventNumber:1 clickCount:1 pressure:1];
    assert([button sendAction:button.action to:button.target]);
    app.click = nil;
}

static void testStatusItem(void) {
    TestRecorder *recorder = [TestRecorder new];
    recorder.shortcut = @"Cmd+Shift+G";
    [recorder applicationDidFinishLaunching:[NSNotification
        notificationWithName:NSApplicationDidFinishLaunchingNotification object:NSApp]];
    assert(recorder.status.button.image && recorder.toggleItem.enabled);
    assert([recorder.toggleItem.title containsString:recorder.shortcut]);
    assert(!recorder.status.menu && recorder.menu.numberOfItems > 0);
    click(recorder, NSEventTypeLeftMouseUp, 0);
    assert(recorder.toggles == 1 && recorder.menus == 0);
    click(recorder, NSEventTypeRightMouseUp, 0);
    click(recorder, NSEventTypeLeftMouseUp, NSEventModifierFlagControl);
    assert(recorder.toggles == 1 && recorder.menus == 2);
    [recorder update:Recording];
    assert(!recorder.status.visible);
    [recorder update:Stopping];
    assert(!recorder.status.visible);
    [recorder update:Encoding];
    assert(recorder.status.visible && !recorder.toggleItem.enabled);
    [recorder update:Idle];
    assert(recorder.status.visible && recorder.status.button.image == recorder.icon);
    click(recorder, NSEventTypeLeftMouseUp, 0);
    assert(recorder.toggles == 2);
    printf("Left-click, secondary clicks, recording visibility and restoration OK\n");
}

int main(int argc, char **argv) {
  @autoreleasepool {
    [TestApplication sharedApplication];
    mac_init();
    testStatusItem();
    Picker *picker = [Picker new];
    PickerPanel *panel = [[PickerPanel alloc] initWithContentRect:NSMakeRect(0,0,500,500)
        styleMask:NSWindowStyleMaskBorderless|NSWindowStyleMaskNonactivatingPanel
        backing:NSBackingStoreBuffered defer:NO];
    Overlay *overlay = [[Overlay alloc] initWithFrame:panel.contentView.bounds];
    panel.contentView = overlay;
    overlay.picker = picker;
    __block CGRect selection = CGRectZero;
    picker.selection = ^(CGDirectDisplayID display, CGRect rect, CGFloat scale) {selection = rect;};
    NSEvent *(^mouse)(NSEventType, CGFloat, CGFloat) = ^NSEvent *(NSEventType type, CGFloat x, CGFloat y) {
       return [NSEvent mouseEventWithType:type location:NSMakePoint(x,y) modifierFlags:0
               timestamp:0 windowNumber:panel.windowNumber context:nil eventNumber:1 clickCount:1 pressure:1];};
    [overlay mouseDown:mouse(NSEventTypeLeftMouseDown,250,375)];
    [overlay mouseUp:mouse(NSEventTypeLeftMouseUp,50,175)];
    assert(CGRectEqualToRect(selection,CGRectMake(50,125,200,200)));
    [overlay mouseDown:mouse(NSEventTypeLeftMouseDown,450,125)];
    [overlay mouseUp:mouse(NSEventTypeLeftMouseUp,700,-200)];
    assert(CGRectEqualToRect(selection,CGRectMake(450,375,50,125)));
    picker.windowMode = YES;
    overlay.windows = @[[NSValue valueWithRect:NSMakeRect(20,25,200,180)],
                        [NSValue valueWithRect:NSMakeRect(0,0,500,500)]];
    [overlay mouseDown:mouse(NSEventTypeLeftMouseDown,80,440)];
    [overlay mouseUp:mouse(NSEventTypeLeftMouseUp,80,440)];
    assert(CGRectEqualToRect(selection,CGRectMake(20,25,200,180)));
    printf("Reverse drag, display clipping and frontmost window selection OK\n");
    NSPasteboard *board = [NSPasteboard pasteboardWithUniqueName];
    NSURL *url = [NSURL fileURLWithPath:@(argv[1])];
    assert(copyGIF(url, board));
    assert(board.pasteboardItems.count == 1);
    assert([[board stringForType:NSPasteboardTypeFileURL] isEqualToString:url.absoluteString]);
    NSData *gif = [board dataForType:@"com.compuserve.gif"];
    assert([gif isEqualToData:[NSData dataWithContentsOfURL:url]]);
    CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)gif,NULL);
    assert(CGImageSourceGetCount(source)>1);
    printf("Private pasteboard preserved the file URL and all %zu GIF frames\n",CGImageSourceGetCount(source));
    CFRelease(source);
    [board releaseGlobally];
  }
}
