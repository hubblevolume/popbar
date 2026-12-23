#pragma once
#import <AppKit/AppKit.h>
#include "popup_panel.h"

// The swelling icons of the floating bar. While the pointer is over the bar its icons move
// into a clear window above it, where they can rise past the edge of the glass. The slots
// that take the clicks never move.

@interface PBLensIcon : NSObject
@property(nonatomic) NSRect slot; // in the bar's coordinates
@property(nonatomic) NSRect rest; // the icon at its normal size
@property(nonatomic, copy) NSString *symbol;
@property(nonatomic, copy) NSString *title;
@end

@interface PBLens : NSObject
@property(nonatomic, readonly) BOOL active;
@property(nonatomic, readonly) BOOL moving;
@property(nonatomic, readonly) NSPanel *window;
@property(nonatomic, readonly) CGFloat rise; // how far an icon may leave the glass
// Called with YES when the icons leave the bar and NO once they are back.
@property(nonatomic, copy) void (^onActive)(BOOL active);
- (instancetype)initWithIcons:(NSArray<PBLensIcon *> *)icons style:(const PBStyle *)style barSize:(NSSize)size;
// `index` is the icon under the pointer, or -1. `quiet` hides its name, for an open second row.
- (void)pointAt:(CGFloat)x index:(NSInteger)index pressed:(BOOL)pressed quiet:(BOOL)quiet over:(NSWindow *)bar;
- (CGFloat)scaleOfIcon:(NSUInteger)index;
- (void)step:(CFTimeInterval)seconds;
- (void)stop;
@end
