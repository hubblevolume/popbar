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

// Configure SF Symbols at their on-screen point size, not at the resolution of
// an intermediate image. Broad, sparse symbols and dense stacked documents
// need different optical sizes to look equally weighted in the same slot.
static NSImage *PBSymbol(NSString *name, CGFloat points) {
    if (!name.length || !isfinite(points) || points <= 0) return nil;
    NSImage *image = [NSImage imageWithSystemSymbolName:name accessibilityDescription:nil];
    if (!image) image = [NSImage imageWithSystemSymbolName:@"ellipsis.circle" accessibilityDescription:nil];
    CGFloat extent = 0.88;
    NSFontWeight weight = NSFontWeightMedium;
    if ([name isEqualToString:@"textformat.abc"]) {
        extent = 0.97; // Leave room for all three counters/stems in the smallest slot.
        weight = NSFontWeightSemibold;
    } else if ([name isEqualToString:@"scissors"] || [name isEqualToString:@"puzzlepiece"]) {
        extent = 0.93;
    } else if ([name isEqualToString:@"envelope"]) {
        extent = 0.91;
        weight = NSFontWeightRegular;
    } else if ([name isEqualToString:@"doc.on.clipboard"]) {
        extent = 0.83;
        weight = NSFontWeightRegular;
    } else if ([name isEqualToString:@"doc.on.doc"]) {
        weight = NSFontWeightRegular;
    } else if ([name isEqualToString:@"link"]) {
        weight = NSFontWeightSemibold;
    }
    NSImageSymbolConfiguration *style = [NSImageSymbolConfiguration
        configurationWithPointSize:MAX(1, points * 0.78) weight:weight scale:NSImageSymbolScaleMedium];
    NSImage *symbol = [image imageWithSymbolConfiguration:style] ?: image;
    NSSize size = symbol.size;
    if (size.width <= 0 || size.height <= 0) return nil;
    NSImage *canvas = [NSImage imageWithSize:NSMakeSize(points, points) flipped:NO
        drawingHandler:^BOOL(NSRect bounds) {
            CGFloat scale = extent * MIN(NSWidth(bounds) / size.width, NSHeight(bounds) / size.height);
            NSSize fit = NSMakeSize(size.width * scale, size.height * scale);
            NSRect target = NSMakeRect(NSMidX(bounds) - fit.width / 2, NSMidY(bounds) - fit.height / 2,
                                       fit.width, fit.height);
            CGContextRef cg = NSGraphicsContext.currentContext.CGContext;
            CGPoint origin = CGContextConvertPointToDeviceSpace(cg, target.origin);
            origin.x = round(origin.x);
            origin.y = round(origin.y);
            // Keep the vector's aspect ratio; snap only the origin to the actual backing grid.
            target.origin = CGContextConvertPointToUserSpace(cg, origin);
            [symbol drawInRect:target];
            return YES;
        }];
    canvas.cacheMode = NSImageCacheNever;
    canvas.template = YES;
    return canvas;
}

// Internal bridge: logical point size controls the same optical profile used
// by the live panel; the bitmap dimensions control only backing resolution.
uint32_t pb_symbol_rgba_at_size(const char *symbol, uint8_t *rgba, size_t pixels, double points) {
    if (!rgba || pixels < 2 || pixels > 128) return 0;
    @autoreleasepool {
        NSImage *glyph = PBSymbol(PBString(symbol), points);
        if (!glyph) return 0;
        NSBitmapImageRep *bitmap = [[NSBitmapImageRep alloc]
            initWithBitmapDataPlanes:NULL pixelsWide:pixels pixelsHigh:pixels
            bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
            colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
        NSGraphicsContext *context = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
        if (!context || !bitmap.bitmapData) return 0;
        [NSGraphicsContext saveGraphicsState];
        NSGraphicsContext.currentContext = context;
        CGContextScaleCTM(context.CGContext, pixels / points, pixels / points);
        NSRect bounds = NSMakeRect(0, 0, points, points);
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

uint32_t pb_symbol_rgba(const char *symbol, uint8_t *rgba, size_t pixels) {
    if (pixels < 16) return 0;
    return pb_symbol_rgba_at_size(symbol, rgba, pixels, MIN(20, pixels));
}

@interface PBPopupView : NSView
@property(nonatomic, strong) NSColor *fillColor;
@property(nonatomic, strong) CAShapeLayer *rimLayer;
@property(nonatomic) CGFloat radius;
- (BOOL)containsPoint:(NSPoint)point;
- (void)updateRim;
- (void)settleRim;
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
}

- (void)updateRim {
    CGFloat scale = MAX(self.window.backingScaleFactor, 1);
    CGFloat line = 1.0 / scale;
    CGRect rim = NSRectToCGRect(NSInsetRect(self.bounds, line / 2, line / 2));
    CGFloat radius = MAX(0, MIN(self.radius - line / 2, MIN(rim.size.width, rim.size.height) / 2));
    CGPathRef path = CGRectIsEmpty(rim) ? NULL : CGPathCreateWithRoundedRect(rim, radius, radius, NULL);
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    _rimLayer.frame = self.layer.bounds;
    _rimLayer.contentsScale = scale;
    _rimLayer.lineWidth = line;
    _rimLayer.path = path;
    [CATransaction commit];
    if (path) CGPathRelease(path);
}

- (void)viewDidChangeBackingProperties {
    [super viewDidChangeBackingProperties];
    [self updateRim];
}

- (void)settleRim {
    if (PBReduceMotion()) return;
    CABasicAnimation *settle = [CABasicAnimation animationWithKeyPath:@"opacity"];
    settle.fromValue = @0.55;
    settle.toValue = @1;
    settle.duration = 0.09;
    settle.timingFunction = [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
    [_rimLayer addAnimation:settle forKey:@"popbar.rimSettle"];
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

- (void)updateInkAfterRelease:(BOOL)release {
    BOOL selected = self.enabled && (_hovered || self.highlighted);
    NSColor *ink = selected ? _hoverText : _foreground;
    if (!self.enabled) ink = [ink colorWithAlphaComponent:0.40 * ink.alphaComponent];
    float opacity = selected ? (self.highlighted ? 0.82 : 1.0) : 0.0;
    float previous = _hoverLayer.opacity;
    [_hoverLayer removeAnimationForKey:@"popbar.release"];
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    _glyphView.contentTintColor = ink;
    _labelView.textColor = ink;
    _hoverLayer.opacity = opacity;
    if (release && previous != opacity && !PBReduceMotion()) {
        CABasicAnimation *settle = [CABasicAnimation animationWithKeyPath:@"opacity"];
        settle.fromValue = @(previous);
        settle.toValue = @(opacity);
        settle.duration = 0.08;
        settle.timingFunction = [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
        [_hoverLayer addAnimation:settle forKey:@"popbar.release"];
    }
    [CATransaction commit];
}

- (void)highlight:(BOOL)flag {
    BOOL wasHighlighted = self.highlighted;
    [super highlight:flag];
    // Press updates immediately, even if a prior release is still settling.
    // Only the button's highlight fill gets a short release animation.
    if (self.highlighted != wasHighlighted) [self updateInkAfterRelease:wasHighlighted];
}

- (void)updateHoverAtWindowPoint:(NSPoint)point {
    PBPopupView *bar = (PBPopupView *)self.superview;
    BOOL hovered = self.enabled && NSPointInRect([self convertPoint:point fromView:nil], self.bounds) &&
                   [bar containsPoint:[bar convertPoint:point fromView:nil]];
    if (_hovered != hovered) {
        _hovered = hovered;
        [self updateInkAfterRelease:NO];
    }
}

- (void)refreshHover {
    [self updateHoverAtWindowPoint:self.window.mouseLocationOutsideOfEventStream];
    [self updateInkAfterRelease:NO];
}
- (void)mouseEntered:(NSEvent *)event { [self updateHoverAtWindowPoint:event.locationInWindow]; }
- (void)mouseMoved:(NSEvent *)event { [self updateHoverAtWindowPoint:event.locationInWindow]; }
- (void)mouseExited:(NSEvent *)event {
    (void)event;
    if (!_hovered) return;
    _hovered = NO;
    [self updateInkAfterRelease:NO];
}
@end

@interface PBPopupPanel : NSPanel
@property(nonatomic) int32_t click;
@property(nonatomic) NSUInteger generation;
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
    if (_click < 0 && !self.ignoresMouseEvents && self.visible &&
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
    bar.radius = isfinite(style->radius) ? MAX(0, style->radius) : 0;
    bar.rimLayer = [CAShapeLayer layer];
    bar.rimLayer.fillColor = nil;
    bar.rimLayer.strokeColor = PBColor(style->border).CGColor;
    [bar.layer addSublayer:bar.rimLayer];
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
        CGFloat centerY = size.height / 2;
        CGFloat side = MAX(0, MIN(style->icon_side, width - 4));
        NSImage *symbol = PBSymbol(PBString(items[i].symbol), side);
        if (!symbol) side = 0;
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
            glyph.imageScaling = NSImageScaleNone;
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
    NSUInteger generation = ++panel.generation;
    panel.click = -1;
    panel.ignoresMouseEvents = YES;
    [panel orderOut:nil];
    // AppKit can notify observers while ordering. A reentrant show owns
    // the window now; never detach its content on return from orderOut:.
    if (panel.generation == generation) panel.contentView = nil;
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
    // Passive/active content both leave immediately; no deferred orderOut
    // can hide a bar that has since been reopened for a new selection.
    pb_panel_hide(handle);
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
        BOOL entering = !panel.visible;
        BOOL passive = style->passive != 0;
        NSUInteger generation = ++panel.generation;
        PBPopupView *bar = PBMakeBar(panel, frame.size, style, items, count);
        if (panel.generation != generation) return;
        panel.click = -1;
        panel.ignoresMouseEvents = YES;
        [panel setFrame:frame display:NO];
        if (panel.generation != generation) return;
        panel.contentView = bar;
        if (panel.generation != generation) return;
        [bar updateRim];
        if (!passive) {
            for (PBPopupButton *button in bar.subviews) [button refreshHover];
            if (entering) [bar settleRim];
        }
        if (panel.generation != generation) return;
        // Content, hit regions, and mouse routing are already final at order-in.
        panel.ignoresMouseEvents = passive;
        [panel orderFrontRegardless];
        if (panel.generation != generation) return;
        [panel displayIfNeeded];
        if (panel.generation == generation) [panel invalidateShadow];
    }
}

int32_t pb_panel_take_click(void *handle) {
    if (!handle) return -1;
    PBPopupPanel *panel = (__bridge PBPopupPanel *)handle;
    int32_t click = panel.click;
    panel.click = -1;
    return click;
}
