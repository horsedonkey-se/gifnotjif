#import "picker.h"

@interface Picker ()
@property(nonatomic, strong) NSMutableArray<NSPanel *> *panels;
@property(nonatomic, copy) Selection selection;
@property(nonatomic) BOOL windowMode;
@end

@interface Overlay : NSView
@property(nonatomic, weak) Picker *picker;
@property(nonatomic, strong) NSArray<NSValue *> *windows;
@property(nonatomic) NSPoint anchor;
@property(nonatomic) NSRect region;
@property(nonatomic) BOOL dragging;
@end

@implementation Overlay
// Flipped local points match ScreenCaptureKit's display-relative sourceRect.
- (BOOL)isFlipped { return YES; }
- (BOOL)acceptsFirstResponder { return YES; }
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }

- (void)resetCursorRects {
    [self addCursorRect:self.bounds cursor:NSCursor.crosshairCursor];
}

- (void)drawRect:(NSRect)dirty {
    [[NSColor colorWithWhite:0 alpha:0.32] setFill];
    NSRectFill(self.bounds);
    if (!NSIsEmptyRect(_region)) {
        [[NSColor colorWithWhite:0 alpha:0.005] setFill];
        NSRectFillUsingOperation(_region, NSCompositingOperationCopy);
        [NSColor.whiteColor setStroke];
        NSFrameRectWithWidth(_region, 2);
    }
    if (_dragging) return;
    NSString *hint = _picker.windowMode
        ? @"Click a window    ·    Space for region    ·    Esc to cancel"
        : @"Drag a region    ·    Space for window    ·    Esc to cancel";
    NSDictionary *style = @{
        NSForegroundColorAttributeName: NSColor.whiteColor,
        NSFontAttributeName: [NSFont systemFontOfSize:14 weight:NSFontWeightMedium]
    };
    NSSize size = [hint sizeWithAttributes:style];
    NSRect label = NSMakeRect(floor((NSWidth(self.bounds) - size.width) / 2),
                              NSHeight(self.bounds) - 100, ceil(size.width), ceil(size.height));
    [[NSColor colorWithWhite:0.09 alpha:0.95] setFill];
    [[NSBezierPath bezierPathWithRoundedRect:NSInsetRect(label, -18, -12)
                                     xRadius:12 yRadius:12] fill];
    [hint drawInRect:label withAttributes:style];
}

- (void)highlight:(NSPoint)point {
    _region = NSZeroRect;
    if (_picker.windowMode) {
        for (NSValue *value in _windows) {
            if (NSPointInRect(point, value.rectValue)) {
                _region = value.rectValue;
                break;
            }
        }
    }
    self.needsDisplay = YES;
}

- (void)keyDown:(NSEvent *)event {
    if (event.keyCode == 53) {
        _picker.selection(0, CGRectZero, 1);
    } else if (event.keyCode == 49 && !event.isARepeat) {
        _picker.windowMode = !_picker.windowMode;
        for (NSPanel *panel in _picker.panels) {
            Overlay *view = (Overlay *)panel.contentView;
            view.dragging = NO;
            [view highlight:[view convertPoint:panel.mouseLocationOutsideOfEventStream fromView:nil]];
        }
    }
}

- (void)mouseMoved:(NSEvent *)event {
    if (_picker.windowMode) [self highlight:[self convertPoint:event.locationInWindow fromView:nil]];
}

- (void)mouseDown:(NSEvent *)event {
    _anchor = [self convertPoint:event.locationInWindow fromView:nil];
    _dragging = !_picker.windowMode;
    [self highlight:_anchor];
}

- (void)mouseDragged:(NSEvent *)event {
    if (!_dragging) return;
    NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
    NSRect rect = NSMakeRect(MIN(_anchor.x, p.x), MIN(_anchor.y, p.y),
                             fabs(p.x - _anchor.x), fabs(p.y - _anchor.y));
    _region = NSIntersectionRect(self.bounds, NSIntegralRect(rect));
    self.needsDisplay = YES;
}

- (void)mouseUp:(NSEvent *)event {
    [self mouseDragged:event];
    _dragging = NO;
    self.needsDisplay = YES;
    if (NSWidth(_region) < 8 || NSHeight(_region) < 8) return;
    NSScreen *screen = self.window.screen;
    _picker.selection([screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue],
                      _region, screen.backingScaleFactor);
}
@end

@interface PickerPanel : NSPanel
@end
@implementation PickerPanel
- (BOOL)canBecomeKeyWindow { return YES; }
@end

@implementation Picker
- (void)show:(Selection)selection {
    _selection = selection;
    _windowMode = NO;
    _panels = [NSMutableArray array];
    NSArray *windows = CFBridgingRelease(CGWindowListCopyWindowInfo(
        kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
    NSPanel *active = nil;
    for (NSScreen *screen in NSScreen.screens) {
        CGDirectDisplayID display = [screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue];
        CGRect bounds = CGDisplayBounds(display);
        NSMutableArray *rects = [NSMutableArray array];
        for (NSDictionary *info in windows) {
            if ([info[(id)kCGWindowLayer] intValue] != 0 ||
                [info[(id)kCGWindowOwnerPID] intValue] == getpid()) continue;
            CGRect frame;
            if (!CGRectMakeWithDictionaryRepresentation(
                    (__bridge CFDictionaryRef)info[(id)kCGWindowBounds], &frame)) continue;
            CGRect visible = CGRectIntersection(bounds, frame);
            if (visible.size.width < 8 || visible.size.height < 8) continue;
            [rects addObject:[NSValue valueWithRect:CGRectOffset(visible, -bounds.origin.x, -bounds.origin.y)]];
        }
        NSPanel *panel = [[PickerPanel alloc] initWithContentRect:screen.frame
            styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
            backing:NSBackingStoreBuffered defer:NO];
        panel.level = NSScreenSaverWindowLevel;
        panel.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
                                   NSWindowCollectionBehaviorFullScreenAuxiliary;
        panel.backgroundColor = NSColor.clearColor;
        panel.opaque = NO;
        panel.hidesOnDeactivate = NO;
        panel.acceptsMouseMovedEvents = YES;
        Overlay *view = [[Overlay alloc] initWithFrame:panel.contentView.bounds];
        view.picker = self;
        view.windows = rects;
        panel.contentView = view;
        [panel makeFirstResponder:view];
        [panel orderFrontRegardless];
        [_panels addObject:panel];
        if (NSPointInRect(NSEvent.mouseLocation, screen.frame)) active = panel;
    }
    [(active ?: _panels.firstObject) makeKeyWindow];
}

- (void)close {
    for (NSPanel *panel in _panels) [panel orderOut:nil];
    _panels = nil;
    _selection = nil;
}
@end
