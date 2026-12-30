#import <AppKit/AppKit.h>

typedef void (^Selection)(CGDirectDisplayID display, CGRect region, CGFloat scale);

@interface Picker : NSObject
- (void)show:(Selection)selection;
- (void)close;
@end
