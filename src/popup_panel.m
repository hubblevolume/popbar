#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#include <math.h>
#include "popup_panel.h"

static NSColor *PBColor(uint32_t rgba) {
    return [NSColor colorWithSRGBRed:((rgba >> 24) & 255) / 255.0
                              green:((rgba >> 16) & 255) / 255.0
                               blue:((rgba >> 8) & 255) / 255.0
                              alpha:(rgba & 255) / 255.0];
}

static NSString *PBString(const char *s) {
    return s ? ([NSString stringWithUTF8String:s] ?: @"") : @"";
}

static NSBezierPath *PBRoundedRect(NSRect rect, CGFloat radius) {
    CGFloat r = MAX(0, MIN(radius, MIN(NSWidth(rect), NSHeight(rect)) / 2));
    return [NSBezierPath bezierPathWithRoundedRect:rect xRadius:r yRadius:r];
}

static BOOL PBReduceMotion(void) {
    return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;
}

// System symbols, not extension thumbnails, keep a consistent visual weight.
// The fixed square canvas centers even wide symbols like Link and Mail.
static NSImage *PBSymbol(NSString *name) {
    if (!name.length) return nil;
    NSImage *image = [NSImage imageWithSystemSymbolName:name accessibilityDescription:nil];
    if (!image) image = [NSImage imageWithSystemSymbolName:@"ellipsis.circle" accessibilityDescription:nil];
    NSImageSymbolConfiguration *style =
        [NSImageSymbolConfiguration configurationWithPointSize:20 weight:NSFontWeightMedium];
    NSImage *symbol = [image imageWithSymbolConfiguration:style] ?: image;
    NSSize size = symbol.size;
    if (size.width <= 0 || size.height <= 0) return nil;
    NSImage *canvas = [NSImage imageWithSize:NSMakeSize(24, 24) flipped:NO
        drawingHandler:^BOOL(NSRect bounds) {
            CGFloat scale = 0.93 * MIN(NSWidth(bounds) / size.width, NSHeight(bounds) / size.height);
            NSSize fit = NSMakeSize(size.width * scale, size.height * scale);
            [symbol drawInRect:NSMakeRect(NSMidX(bounds) - fit.width / 2, NSMidY(bounds) - fit.height / 2,
                                        fit.width, fit.height)];
            return YES;
        }];
    canvas.template = YES;
    return canvas;
}

uint32_t pb_symbol_rgba(const char *symbol, uint8_t *rgba, size_t pixels) {
    if (!rgba || pixels < 16 || pixels > 128) return 0;
    @autoreleasepool {
        NSImage *glyph = PBSymbol(PBString(symbol));
        if (!glyph) return 0;
        NSBitmapImageRep *bitmap = [[NSBitmapImageRep alloc]
            initWithBitmapDataPlanes:NULL pixelsWide:pixels pixelsHigh:pixels
            bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
            colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
        NSGraphicsContext *context = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
        if (!context || !bitmap.bitmapData) return 0;
        [NSGraphicsContext saveGraphicsState];
        NSGraphicsContext.currentContext = context;
        NSRect bounds = NSMakeRect(0, 0, pixels, pixels);
        [NSColor.clearColor setFill];
        NSRectFillUsingOperation(bounds, NSCompositingOperationCopy);
        [glyph drawInRect:bounds];
        [NSGraphicsContext restoreGraphicsState];
        BOOL drawn = NO;
        for (size_t y = 0; y < pixels; ++y) {
            const uint8_t *row = bitmap.bitmapData + y * bitmap.bytesPerRow;
            for (size_t x = 0; x < pixels; ++x) {
                size_t offset = (y * pixels + x) * 4;
                rgba[offset] = rgba[offset + 1] = rgba[offset + 2] = 255;
                rgba[offset + 3] = row[x * 4 + 3];
                drawn |= rgba[offset + 3] != 0;
            }
        }
        return drawn;
    }
}

@interface PBPopupView : NSView
@property(nonatomic, strong) NSColor *fillColor;
@property(nonatomic, strong) NSColor *borderColor;
@property(nonatomic) CGFloat radius;
- (BOOL)containsPoint:(NSPoint)point;
@end

@implementation PBPopupView
- (BOOL)containsPoint:(NSPoint)point {
    return NSPointInRect(point, self.bounds) && [PBRoundedRect(self.bounds, _radius) containsPoint:point];
}

- (NSView *)hitTest:(NSPoint)point {
    return [self containsPoint:[self convertPoint:point fromView:self.superview]]
        ? [super hitTest:point] : nil;
}

- (void)drawRect:(NSRect)dirtyRect {
    [NSColor.clearColor setFill];
    NSRectFillUsingOperation(dirtyRect, NSCompositingOperationCopy);
    [_fillColor setFill];
    [PBRoundedRect(self.bounds, _radius) fill];
    CGFloat line = 1.0 / MAX(self.window.backingScaleFactor, 1);
    NSBezierPath *rim = PBRoundedRect(NSInsetRect(self.bounds, line / 2, line / 2), _radius - line / 2);
    rim.lineWidth = line;
    [_borderColor setStroke];
    [rim stroke];
}
@end

@interface PBPopupButton : NSButton
@property(nonatomic, strong) NSImageView *glyphView;
@property(nonatomic, strong) NSTextField *labelView;
@property(nonatomic, strong) CALayer *hoverLayer;
@property(nonatomic, strong) NSColor *foreground;
@property(nonatomic, strong) NSColor *hoverText;
- (void)refreshHover;
@end

@implementation PBPopupButton {
    NSTrackingArea *_tracking;
    BOOL _hovered;
}

- (BOOL)acceptsFirstMouse:(NSEvent *)event { (void)event; return self.enabled; }
- (BOOL)needsPanelToBecomeKey { return NO; }

- (NSView *)hitTest:(NSPoint)point {
    // Both the label and icon are decorative; the native button owns the click.
    return [super hitTest:point] ? self : nil;
}

- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    if (_tracking) return;
    NSTrackingAreaOptions options = NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved |
        NSTrackingActiveAlways | NSTrackingInVisibleRect;
    _tracking = [[NSTrackingArea alloc] initWithRect:NSZeroRect options:options owner:self userInfo:nil];
    [self addTrackingArea:_tracking];
}

- (void)updateInk {
    BOOL selected = self.enabled && (_hovered || self.highlighted);
    NSColor *ink = selected ? _hoverText : _foreground;
    if (!self.enabled) ink = [ink colorWithAlphaComponent:0.40 * ink.alphaComponent];
    _glyphView.contentTintColor = ink;
    _labelView.textColor = ink;
    [CATransaction begin];
    [CATransaction setDisableActions:PBReduceMotion() || !_hoverLayer.presentationLayer];
    [CATransaction setAnimationDuration:0.14];
    [CATransaction setAnimationTimingFunction:
        [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut]];
    _hoverLayer.opacity = selected ? (self.highlighted ? 0.82 : 1.0) : 0.0;
    // The highlight blooms out of the centre and the glyph lifts a hair,
    // matching the Dock-like motion in the in-app bar.
    _hoverLayer.transform = selected
        ? CATransform3DIdentity
        : CATransform3DMakeScale(0.86, 0.86, 1);
    _glyphView.layer.transform = selected
        ? CATransform3DMakeScale(1.06, 1.06, 1)
        : CATransform3DIdentity;
    [CATransaction commit];
}

- (void)highlight:(BOOL)flag {
    [super highlight:flag];
    [self updateInk];
}

- (void)updateHoverAtWindowPoint:(NSPoint)point {
    PBPopupView *bar = (PBPopupView *)self.superview;
    BOOL hovered = self.enabled && NSPointInRect([self convertPoint:point fromView:nil], self.bounds) &&
                   [bar containsPoint:[bar convertPoint:point fromView:nil]];
    if (_hovered != hovered) {
        _hovered = hovered;
        [self updateInk];
    }
}

- (void)refreshHover {
    [self updateHoverAtWindowPoint:self.window.mouseLocationOutsideOfEventStream];
    [self updateInk];
}
- (void)mouseEntered:(NSEvent *)event { [self updateHoverAtWindowPoint:event.locationInWindow]; }
- (void)mouseMoved:(NSEvent *)event { [self updateHoverAtWindowPoint:event.locationInWindow]; }
- (void)mouseExited:(NSEvent *)event { (void)event; _hovered = NO; [self updateInk]; }
@end

@interface PBPopupPanel : NSPanel
@property(nonatomic) int32_t click;
@property(nonatomic) NSUInteger generation;
@property(nonatomic) BOOL dismissing;
- (void)recordClick:(NSButton *)sender;
@end

@implementation PBPopupPanel
- (BOOL)canBecomeKeyWindow { return NO; }
- (BOOL)canBecomeMainWindow { return NO; }
- (NSRect)constrainFrameRect:(NSRect)frame toScreen:(NSScreen *)screen {
    (void)screen;
    return frame; // The caller owns placement, including on secondary displays.
}

- (void)recordClick:(NSButton *)sender {
    if (_click < 0 && !self.dismissing && !self.ignoresMouseEvents && self.visible &&
        sender.enabled && sender.superview == self.contentView) {
        _click = (int32_t)sender.tag;
    }
}
@end

static BOOL PBFrame(double x, double y, const PBStyle *style, const PBItem *items,
                    size_t count, NSRect *frame) {
    if (!style || !items || count == 0 || count > INT32_MAX ||
        !isfinite(style->height) || style->height <= 0) return NO;
    double width = 0;
    for (size_t i = 0; i < count; ++i) {
        if (!isfinite(items[i].width) || items[i].width < 0) return NO;
        width += items[i].width;
    }
    NSScreen *primary = NSScreen.screens.firstObject;
    if (!primary || !isfinite(width) || width <= 0) return NO;
    double left = NSMinX(primary.frame) + x;
    double bottom = NSMaxY(primary.frame) - y - style->height;
    if (!isfinite(left + width) || !isfinite(bottom + style->height)) return NO;
    *frame = NSMakeRect(left, bottom, width, style->height);
    return YES;
}

static NSTextField *PBLabel(NSString *title, NSFont *font, CGFloat width, CGFloat centerY) {
    NSTextField *label = [NSTextField labelWithString:title];
    label.font = font;
    label.lineBreakMode = NSLineBreakByTruncatingTail;
    label.alignment = NSTextAlignmentCenter;
    [label setAccessibilityElement:NO];
    CGFloat height = ceil(label.fittingSize.height);
    label.frame = NSMakeRect(0, centerY - height / 2, width, height);
    return label;
}

static PBPopupView *PBMakeBar(PBPopupPanel *panel, NSSize size, const PBStyle *style,
                              const PBItem *items, size_t count) {
    PBPopupView *bar = [[PBPopupView alloc] initWithFrame:NSMakeRect(0, 0, size.width, size.height)];
    bar.wantsLayer = YES;
    bar.fillColor = PBColor(style->background);
    bar.borderColor = PBColor(style->border);
    bar.radius = isfinite(style->radius) ? MAX(0, style->radius) : 0;
    NSColor *foreground = PBColor(style->foreground);
    NSColor *hoverFill = PBColor(style->highlight);
    NSColor *hoverText = PBColor(style->highlight_text);
    CGFloat requestedSize = isfinite(style->font_size) && style->font_size > 0
        ? style->font_size : NSFont.smallSystemFontSize;
    CGFloat fontSize = MAX(1, MIN(requestedSize, size.height * 0.65));
    NSFont *font = [NSFont systemFontOfSize:fontSize weight:NSFontWeightMedium];
    if (style->passive) {
        NSTextField *notice = PBLabel(PBString(items[0].title), font, MAX(0, size.width - 16), size.height / 2);
        [notice setFrameOrigin:NSMakePoint(8, NSMinY(notice.frame))];
        notice.textColor = foreground;
        [bar addSubview:notice];
        return bar;
    }

    CGFloat left = 0;
    for (size_t i = 0; i < count; ++i) {
        CGFloat width = items[i].width;
        if (width == 0) continue;
        NSString *title = PBString(items[i].title);
        NSImage *symbol = PBSymbol(PBString(items[i].symbol));
        CGFloat centerY = size.height / 2;
        CGFloat side = symbol ? MAX(0, MIN(style->icon_side, width - 4)) : 0;
        BOOL showTitle = style->show_labels && title.length;
        CGFloat gap = showTitle && side > 0 ? style->label_gap : 0;
        CGFloat cap = width - side - gap - 2 * style->padding;
        CGFloat labelWidth = showTitle ? MIN(MAX(0, cap), ceil([title sizeWithAttributes:@{NSFontAttributeName: font}].width)) : 0;
        if (labelWidth <= 1) labelWidth = gap = 0;
        CGFloat x = (width - side - gap - labelWidth) / 2;

        PBPopupButton *button = [[PBPopupButton alloc] initWithFrame:NSMakeRect(left, 0, width, size.height)];
        [button setButtonType:NSButtonTypeMomentaryChange];
        button.wantsLayer = YES;
        button.bordered = NO;
        button.title = @"";
        button.foreground = foreground;
        button.hoverText = hoverText;
        button.toolTip = items[i].enabled ? title : [title stringByAppendingString:@" · 暂不可用"];
        [button setAccessibilityLabel:title];
        button.enabled = items[i].enabled != 0;
        button.tag = (NSInteger)i;
        button.target = panel;
        button.action = @selector(recordClick:);
        [button sendActionOn:NSEventMaskLeftMouseUp];

        CALayer *hover = [CALayer layer];
        hover.frame = NSInsetRect(button.bounds, MIN(2.0, width / 4), 3);
        hover.cornerRadius = MAX(2, bar.radius - 3);
        hover.backgroundColor = hoverFill.CGColor;
        hover.opacity = 0;
        [button.layer addSublayer:hover];
        button.hoverLayer = hover;
        if (side > 0) {
            NSImageView *glyph = [[NSImageView alloc] initWithFrame:NSMakeRect(x, centerY - side / 2, side, side)];
            glyph.image = symbol;
            glyph.imageScaling = NSImageScaleProportionallyUpOrDown;
            glyph.wantsLayer = YES;
            [glyph setAccessibilityElement:NO];
            [button addSubview:glyph];
            button.glyphView = glyph;
        }
        if (labelWidth > 0) {
            NSTextField *label = PBLabel(title, font, labelWidth, centerY);
            label.wantsLayer = YES;
            [label setFrameOrigin:NSMakePoint(x + side + gap, NSMinY(label.frame))];
            [button addSubview:label];
            button.labelView = label;
        }
        [bar addSubview:button];
        left += width;
    }
    return bar;
}

static void PBHideNow(PBPopupPanel *panel) {
    panel.generation++;
    panel.dismissing = NO;
    panel.click = -1;
    panel.ignoresMouseEvents = YES;
    [panel orderOut:nil];
    panel.contentView = nil;
}

void *pb_panel_create(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        PBPopupPanel *panel = [[PBPopupPanel alloc] initWithContentRect:NSMakeRect(0, 0, 1, 1)
            styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
              backing:NSBackingStoreBuffered defer:YES];
        panel.click = -1;
        panel.releasedWhenClosed = NO;
        panel.becomesKeyOnlyIfNeeded = YES;
        panel.hidesOnDeactivate = NO;
        panel.opaque = NO;
        panel.backgroundColor = NSColor.clearColor;
        panel.hasShadow = YES;
        panel.level = NSStatusWindowLevel;
        panel.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
            NSWindowCollectionBehaviorFullScreenAuxiliary | NSWindowCollectionBehaviorIgnoresCycle;
        panel.animationBehavior = NSWindowAnimationBehaviorNone;
        panel.movable = NO;
        panel.acceptsMouseMovedEvents = YES;
        return (__bridge_retained void *)panel;
    }
}

void pb_panel_destroy(void *handle) {
    @autoreleasepool {
        PBPopupPanel *panel = (__bridge_transfer PBPopupPanel *)handle;
        PBHideNow(panel);
        [panel close];
    }
}

void pb_panel_hide(void *handle) {
    @autoreleasepool { PBHideNow((__bridge PBPopupPanel *)handle); }
}

void pb_panel_dismiss(void *handle) {
    @autoreleasepool {
        PBPopupPanel *panel = (__bridge PBPopupPanel *)handle;
        if (!panel.visible || PBReduceMotion()) { PBHideNow(panel); return; }
        if (panel.dismissing) return;
        panel.dismissing = YES;
        panel.ignoresMouseEvents = YES;
        panel.click = -1;
        NSView *view = panel.contentView;
        CALayer *layer = view.layer;
        CABasicAnimation *fade = [CABasicAnimation animationWithKeyPath:@"opacity"];
        fade.fromValue = @(layer.presentationLayer ? layer.presentationLayer.opacity : 1.0);
        fade.toValue = @0;
        fade.duration = 0.12;
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        layer.opacity = 0;
        [layer addAnimation:fade forKey:@"popbar.opacity"];
        [CATransaction commit];
        NSUInteger generation = ++panel.generation;
        __weak PBPopupPanel *weakPanel = panel;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 120 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
            PBPopupPanel *current = weakPanel;
            if (current && current.generation == generation) PBHideNow(current);
        });
    }
}

void pb_panel_show(void *handle, double x, double y, const PBStyle *style,
                   const PBItem *items, size_t count) {
    if (!handle) return;
    @autoreleasepool {
        PBPopupPanel *panel = (__bridge PBPopupPanel *)handle;
        NSRect frame;
        if (!PBFrame(x, y, style, items, count, &frame)) {
            PBHideNow(panel);
            return;
        }
        BOOL entering = !panel.visible || panel.dismissing;
        PBPopupView *bar = PBMakeBar(panel, frame.size, style, items, count);
        panel.generation++;
        panel.dismissing = NO;
        panel.click = -1;
        panel.ignoresMouseEvents = style->passive != 0;
        [panel setFrame:frame display:NO];
        panel.contentView = bar;
        [panel orderFrontRegardless];
        if (!style->passive) {
            for (PBPopupButton *button in bar.subviews) [button refreshHover];
            if (entering && !PBReduceMotion()) {
                CAMediaTimingFunction *ease = [CAMediaTimingFunction functionWithControlPoints:0.22 :1 :0.36 :1];
                // One transform keyframe covers both scale and the small rise,
                // so the bar pops out of the selection with a light spring.
                CATransform3D from = CATransform3DConcat(
                    CATransform3DMakeScale(0.84, 0.84, 1),
                    CATransform3DMakeTranslation(0, 7, 0));
                CATransform3D over = CATransform3DConcat(
                    CATransform3DMakeScale(1.022, 1.022, 1),
                    CATransform3DMakeTranslation(0, -0.6, 0));
                CAKeyframeAnimation *grow = [CAKeyframeAnimation animationWithKeyPath:@"transform"];
                grow.values = @[
                    [NSValue valueWithCATransform3D:from],
                    [NSValue valueWithCATransform3D:over],
                    [NSValue valueWithCATransform3D:CATransform3DIdentity]
                ];
                grow.keyTimes = @[@0.0, @0.55, @1.0];
                grow.timingFunctions = @[ease, ease];
                grow.duration = 0.32;
                [bar.layer addAnimation:grow forKey:@"popbar.appear"];
                CABasicAnimation *fade = [CABasicAnimation animationWithKeyPath:@"opacity"];
                fade.fromValue = @0.0;
                fade.toValue = @1.0;
                fade.duration = 0.14;
                fade.timingFunction = ease;
                [bar.layer addAnimation:fade forKey:@"popbar.opacity"];
            }
        }
        [panel displayIfNeeded];
        [panel invalidateShadow];
    }
}

int32_t pb_panel_take_click(void *handle) {
    if (!handle) return -1;
    PBPopupPanel *panel = (__bridge PBPopupPanel *)handle;
    int32_t click = panel.click;
    panel.click = -1;
    return click;
}
