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
    // The small standalone AppKit host has no Rust renderer. Keep the native
    // symbol path for it and for extension glyphs outside our nine marks.
    extern uint32_t pb_action_glyph_rgba(const char *, uint8_t *, size_t) __attribute__((weak_import));
    if (pb_action_glyph_rgba && points >= 4 && points <= 64) {
        static NSCache<NSString *, NSImage *> *cache;
        static dispatch_once_t once;
        dispatch_once(&once, ^{ cache = [[NSCache alloc] init]; cache.countLimit = 96; });
        NSString *key = [NSString stringWithFormat:@"%@-%g", name, (double)points];
        NSImage *cached = [cache objectForKey:key];
        if (cached) return cached;
        NSInteger side = (NSInteger)ceil(points * 2);
        NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
            pixelsWide:side pixelsHigh:side bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES
            isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bitmapFormat:NSBitmapFormatAlphaNonpremultiplied
            bytesPerRow:side*4 bitsPerPixel:32];
        if (rep.bitmapData && pb_action_glyph_rgba(name.UTF8String, rep.bitmapData, (size_t)side)) {
            rep.size = NSMakeSize(points, points);
            NSImage *mark = [[NSImage alloc] initWithSize:rep.size];
            [mark addRepresentation:rep]; mark.template = YES;
            [cache setObject:mark forKey:key];
            return mark;
        }
    }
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

// This is paint only, even for clients that hit-test the layer tree directly.
@interface PBSelectionStroke : CALayer
@end
@implementation PBSelectionStroke
- (CALayer *)hitTest:(CGPoint)point { (void)point; return nil; }
@end

@interface PBPopupView : NSView
@property(nonatomic, strong) NSColor *fillColor;
@property(nonatomic, strong) CAShapeLayer *rimLayer;
@property(nonatomic, weak) CALayer *selectionStroke;
@property(nonatomic) CGFloat radius;
- (BOOL)containsPoint:(NSPoint)point;
- (void)updateRim;
- (void)showSelectionStrokeWithColor:(NSColor *)color;
- (void)cancelSelectionStroke;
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

- (void)cancelSelectionStroke {
    CALayer *stroke = _selectionStroke;
    if (!stroke) return;
    _selectionStroke = nil;
    [stroke removeFromSuperlayer];
    [stroke removeAllAnimations];
}

- (void)showSelectionStrokeWithColor:(NSColor *)color {
    CALayer *host = self.layer;
    CGRect b = host.bounds;
    CGFloat h = 1.5, inset = 1.5;
    CGFloat w = MIN(68, 0.40 * CGRectGetWidth(b));
    if (w <= 0 || CGRectGetHeight(b) < 2 * inset + h) return;
    // Keep even a very short, round bar's stroke inside its shoulders.
    CGFloat r = MIN(_radius, MIN(CGRectGetWidth(b), CGRectGetHeight(b)) / 2);
    if (r > inset) w = MIN(w, CGRectGetWidth(b) - 2 * (r - sqrt(inset * (2 * r - inset))));

    CALayer *stroke = [PBSelectionStroke layer];
    stroke.name = @"popbar.selectionStroke";
    stroke.bounds = CGRectMake(0, 0, w, h);
    stroke.position = CGPointMake(CGRectGetMidX(b), host.contentsAreFlipped
        ? CGRectGetMinY(b) + inset + h / 2 : CGRectGetMaxY(b) - inset - h / 2);
    stroke.backgroundColor = [color colorWithAlphaComponent:1].CGColor;
    stroke.cornerRadius = h / 2;
    stroke.zPosition = 1;
    stroke.opacity = 0;
    CABasicAnimation *grow = [CABasicAnimation animationWithKeyPath:@"bounds.size.width"];
    grow.fromValue = @(MIN(w, 8));
    grow.toValue = @(w);
    grow.duration = 0.115;
    grow.timingFunction = [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
    CAKeyframeAnimation *fade = [CAKeyframeAnimation animationWithKeyPath:@"opacity"];
    fade.values = @[@0.55, @0.55, @0];
    fade.keyTimes = @[@0, @0.5, @1];
    fade.duration = 0.160;

    __weak PBPopupView *owner = self;
    __weak CALayer *original = stroke;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    [CATransaction setCompletionBlock:^{
        // A cancelled animation can also complete. Never touch a replacement.
        PBPopupView *bar = owner;
        CALayer *finished = original;
        if (finished && bar.selectionStroke == finished) [bar cancelSelectionStroke];
    }];
    [host addSublayer:stroke];
    _selectionStroke = stroke;
    [stroke addAnimation:grow forKey:@"popbar.signatureExpand"];
    [stroke addAnimation:fade forKey:@"popbar.signatureFade"];
    [CATransaction commit];
}

- (void)viewDidChangeBackingProperties {
    [super viewDidChangeBackingProperties];
    [self updateRim];
}
@end

// Keep AppKit's backing-layer anchor and layout untouched. Offset the scale so
// the glyph's center, rather than a possibly off-center anchor, is its pivot.
// Translation is in the superlayer's coordinates, including inherited flips.
static NSValue *PBGlyphPose(CALayer *glyph, CGFloat lift, CGFloat scale) {
    CATransform3D pose = CATransform3DMakeScale(scale, scale, 1);
    if (scale != 1) {
        pose.m41 = (scale - 1) * (glyph.anchorPoint.x - 0.5) * CGRectGetWidth(glyph.bounds);
        pose.m42 = (scale - 1) * (glyph.anchorPoint.y - 0.5) * CGRectGetHeight(glyph.bounds);
    }
    pose.m42 += glyph.superlayer.contentsAreFlipped ? -lift : lift;
    return [NSValue valueWithCATransform3D:pose];
}

// Called with implicit actions disabled. One animation owns each property;
// always install its final model value so detaching a bar needs no cleanup.
static void PBTransition(CALayer *layer, NSString *property, NSString *key,
                         id from, id to, CFTimeInterval duration) {
    if (!layer) return;
    if (duration > 0 && !from) {
        CABasicAnimation *active = (CABasicAnimation *)[layer animationForKey:key];
        // A rapid reversal may precede the first commit: the presentation
        // layer does not exist yet, but the outgoing animation has a start.
        from = active ? ([layer.presentationLayer valueForKey:property] ?: active.fromValue)
                      : [layer valueForKey:property];
    }
    [layer removeAnimationForKey:key];
    [layer setValue:to forKey:property];
    if (duration <= 0 || [from isEqual:to]) return;
    CABasicAnimation *animation = [CABasicAnimation animationWithKeyPath:property];
    animation.fromValue = from;
    animation.toValue = to;
    animation.duration = duration;
    animation.timingFunction = [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
    [layer addAnimation:animation forKey:key];
}

@interface PBPopupButton : NSButton
@property(nonatomic, strong) NSImageView *glyphView;
@property(nonatomic, strong) NSTextField *labelView;
@property(nonatomic, strong) CALayer *hoverLayer;
@property(nonatomic, strong) NSColor *foreground;
@property(nonatomic, strong) NSColor *hoverText;
- (BOOL)prepareAtWindowPoint:(NSPoint)point entering:(BOOL)entering;
- (void)setInkPressed:(BOOL)pressed;
@end

// The mouse tracker can highlight the cell directly without sending
// -[NSButton highlight:]. Keep native drag-out/re-entry tracking in charge.
@interface PBPopupButtonCell : NSButtonCell
@end
@implementation PBPopupButtonCell
- (void)highlight:(BOOL)flag withFrame:(NSRect)frame inView:(NSView *)view {
    [super highlight:flag withFrame:frame inView:view];
    if ([view isKindOfClass:PBPopupButton.class]) [(PBPopupButton *)view setInkPressed:flag];
}
@end

@implementation PBPopupButton {
    NSTrackingArea *_tracking;
    BOOL _hovered, _inkPressed, _trackingMouse;
}
+ (Class)cellClass { return PBPopupButtonCell.class; }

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

- (void)updateInkWithDuration:(CFTimeInterval)duration entering:(BOOL)entering {
    BOOL pressed = _inkPressed && self.enabled;
    BOOL selected = self.enabled && (_hovered || pressed);
    BOOL motion = self.enabled && !PBReduceMotion();
    BOOL lifted = motion && _hovered && !pressed;
    BOOL appear = motion && entering && !selected;
    if (!motion || pressed) duration = 0;
    NSColor *ink = selected ? _hoverText : _foreground;
    if (!self.enabled) ink = [ink colorWithAlphaComponent:0.40 * ink.alphaComponent];

    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    _glyphView.contentTintColor = ink;
    _labelView.textColor = ink;
    PBTransition(_hoverLayer, @"opacity", @"popbar.fill", nil,
                 @(pressed ? 0.82f : selected ? 1.f : 0.f), duration);
    CALayer *glyph = _glyphView.layer;
    if (glyph) {
        PBTransition(glyph, @"transform", @"popbar.glyphPose",
                     appear ? PBGlyphPose(glyph, -1, 1) : nil,
                     PBGlyphPose(glyph, lifted ? 1 : 0, lifted ? 1.06 : 1),
                     appear ? 0.120 : duration);
        PBTransition(glyph, @"opacity", @"popbar.glyphOpacity", appear ? @0.8f : nil,
                     @1.f, appear ? 0.120 : duration);
    }
    [CATransaction commit];
}

- (void)setInkPressed:(BOOL)pressed {
    pressed = pressed && self.enabled;
    if (_trackingMouse && !pressed) {
        NSEvent *event = NSApp.currentEvent;
        if (event.window == self.window &&
            (event.type == NSEventTypeLeftMouseDragged || event.type == NSEventTypeLeftMouseUp)) {
            _hovered = [self containsWindowPoint:event.locationInWindow];
        }
    }
    if (pressed == _inkPressed) return;
    _inkPressed = pressed;
    if (pressed) [(PBPopupView *)self.superview cancelSelectionStroke];
    [self updateInkWithDuration:pressed ? 0 : 0.080 entering:NO];
}

- (void)highlight:(BOOL)flag {
    [super highlight:flag];
    [self setInkPressed:flag];
}

- (void)mouseDown:(NSEvent *)event {
    if (!self.enabled) { [super mouseDown:event]; return; }
    // AppKit can enter its synchronous mouse tracker without first calling
    // either public highlight method. Paint down before handing it the event.
    _trackingMouse = YES;
    _hovered = [self containsWindowPoint:event.locationInWindow];
    [self setInkPressed:YES];
    [super mouseDown:event]; // Owns dragging, cancellation and target/action.
    [self setInkPressed:NO];
    _trackingMouse = NO;
}

- (BOOL)containsWindowPoint:(NSPoint)point {
    PBPopupView *bar = (PBPopupView *)self.superview;
    return self.enabled && NSPointInRect([self convertPoint:point fromView:nil], self.bounds) &&
           [bar containsPoint:[bar convertPoint:point fromView:nil]];
}

- (BOOL)prepareAtWindowPoint:(NSPoint)point entering:(BOOL)entering {
    _hovered = [self containsWindowPoint:point];
    [self updateInkWithDuration:0 entering:entering];
    return _hovered;
}

- (void)setPointerHovered:(BOOL)hovered {
    if (_hovered == hovered) return;
    _hovered = hovered;
    if (hovered) [(PBPopupView *)self.superview cancelSelectionStroke];
    [self updateInkWithDuration:hovered ? 0.100 : 0.075 entering:NO];
}
- (void)mouseEntered:(NSEvent *)event { [self setPointerHovered:[self containsWindowPoint:event.locationInWindow]]; }
- (void)mouseMoved:(NSEvent *)event { [self setPointerHovered:[self containsWindowPoint:event.locationInWindow]]; }
- (void)mouseExited:(NSEvent *)event { (void)event; [self setPointerHovered:NO]; }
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

static NSTextField *PBLabel(NSString *title, NSFont *font, CGFloat x, CGFloat width, CGFloat centerY) {
    NSTextField *label = [NSTextField labelWithString:title];
    label.font = font;
    // AppKit's truncation cell reserves room for an ellipsis even when all the
    // glyphs fit the measured ink rect. Only truncate genuinely capped labels.
    CGFloat inkWidth = [title sizeWithAttributes:@{NSFontAttributeName:font}].width;
    label.lineBreakMode = inkWidth <= width ? NSLineBreakByClipping : NSLineBreakByTruncatingTail;
    label.alignment = NSTextAlignmentCenter;
    [label setAccessibilityElement:NO];
    CGFloat height = ceil(label.fittingSize.height);
    // RowLayout budgets ink width; even a borderless native label reserves
    // horizontal alignment insets. Fit its cell around the same text rect.
    NSEdgeInsets insets = label.alignmentRectInsets;
    label.frame = NSMakeRect(x - insets.left, centerY - height / 2,
                             width + insets.left + insets.right, height);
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
        NSTextField *notice = PBLabel(PBString(items[0].title), font, 8, MAX(0, size.width - 16), size.height / 2);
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
            NSTextField *label = PBLabel(title, font, x + side + gap, labelWidth, centerY);
            label.wantsLayer = YES;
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
            // Sample the pointer once in final window geometry. All glyphs
            // enter in one transaction; an already-hovered glyph starts posed.
            BOOL hasEnabled = NO, initiallyHovered = NO;
            [CATransaction begin];
            // The window's first display attaches AppKit's glyph layers and
            // resets their geometry. Do it before posing, in this transaction,
            // so the first frame uses the actual host orientation and scale.
            [panel displayIfNeeded];
            if (panel.generation != generation) { [CATransaction commit]; return; }
            NSPoint pointer = panel.mouseLocationOutsideOfEventStream;
            for (PBPopupButton *button in bar.subviews) {
                if (button.enabled) hasEnabled = YES;
                if ([button prepareAtWindowPoint:pointer entering:entering]) initiallyHovered = YES;
            }
            if (entering && hasEnabled && !initiallyHovered && !PBReduceMotion()) {
                [bar showSelectionStrokeWithColor:PBColor(style->foreground)];
            }
            [CATransaction commit];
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
