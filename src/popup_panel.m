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

static NSImage *PBRoundedMaskImage(NSSize size, CGFloat radius) {
    if (size.width <= 0 || size.height <= 0) return nil;
    NSImage *mask = [NSImage imageWithSize:size flipped:NO
        drawingHandler:^BOOL(NSRect bounds) {
            [NSColor.clearColor setFill];
            NSRectFill(bounds);
            [NSColor.blackColor setFill];
            [PBRoundedRect(bounds, radius) fill];
            return YES;
        }];
    mask.cacheMode = NSImageCacheNever;
    return mask;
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
        extent = 0.97;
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
            target.origin = CGContextConvertPointToUserSpace(cg, origin);
            [symbol drawInRect:target];
            return YES;
        }];
    canvas.cacheMode = NSImageCacheNever;
    canvas.template = YES;
    return canvas;
}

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

@interface PBBackdropView : NSVisualEffectView
@end
@implementation PBBackdropView
- (NSView *)hitTest:(NSPoint)point { (void)point; return nil; }
@end

// Decorative layers never intercept pointer hit-testing.
@interface PBSelectionStroke : CALayer
@end
@implementation PBSelectionStroke
- (CALayer *)hitTest:(CGPoint)point { (void)point; return nil; }
@end

@class PBPopupButton;

@interface PBPopupView : NSView
@property(nonatomic, strong) PBBackdropView *backdropView;
@property(nonatomic, strong) CALayer *tintLayer;
@property(nonatomic, strong) CALayer *specularLayer;
@property(nonatomic, strong) CALayer *hoverPillLayer;
@property(nonatomic, strong) NSColor *fillColor;
@property(nonatomic, strong) CAShapeLayer *rimLayer;
@property(nonatomic, weak) CALayer *selectionStroke;
@property(nonatomic, strong) NSMutableArray<PBPopupButton *> *actionButtons;
@property(nonatomic, weak) PBPopupButton *hoveredButton;
@property(nonatomic) BOOL pillVisible;
@property(nonatomic) CGFloat radius;
@property(nonatomic) uint32_t materialMode;
@property(nonatomic) uint32_t popupUnder;
- (BOOL)containsPoint:(NSPoint)point;
- (void)updateRim;
- (void)showSelectionStrokeWithColor:(NSColor *)color;
- (void)cancelSelectionStroke;
- (void)updateHoverForButton:(PBPopupButton *)button hovered:(BOOL)hovered pressed:(BOOL)pressed animated:(BOOL)animated;
@end

// Keep AppKit's backing-layer anchor and layout untouched. Offset the scale so
// the layer's center, rather than a possibly off-center anchor, is its pivot.
static CATransform3D PBCenteredScaleTransform(CALayer *layer, CGFloat lift, CGFloat scale) {
    CATransform3D pose = CATransform3DMakeScale(scale, scale, 1);
    if (scale != 1 && layer) {
        pose.m41 = (scale - 1) * (layer.anchorPoint.x - 0.5) * CGRectGetWidth(layer.bounds);
        pose.m42 = (scale - 1) * (layer.anchorPoint.y - 0.5) * CGRectGetHeight(layer.bounds);
    }
    if (lift != 0 && layer.superlayer) {
        pose.m42 += layer.superlayer.contentsAreFlipped ? -lift : lift;
    }
    return pose;
}

static NSValue *PBGlyphPose(CALayer *glyph, CGFloat lift, CGFloat scale) {
    return [NSValue valueWithCATransform3D:PBCenteredScaleTransform(glyph, lift, scale)];
}

// Called with implicit actions disabled. One animation owns each property;
// always install its final model value so detaching a bar needs no cleanup.
static void PBTransition(CALayer *layer, NSString *property, NSString *key,
                         id from, id to, CFTimeInterval duration, BOOL springy) {
    if (!layer) return;
    if (duration > 0 && !from) {
        CAAnimation *active = [layer animationForKey:key];
        id fallback = [active isKindOfClass:CABasicAnimation.class]
            ? ((CABasicAnimation *)active).fromValue : nil;
        from = active ? ([layer.presentationLayer valueForKey:property] ?: fallback)
                      : [layer valueForKey:property];
    }
    [layer removeAnimationForKey:key];
    [layer setValue:to forKey:property];
    if (duration <= 0 || [from isEqual:to]) return;
    if (springy) {
        CASpringAnimation *spring = [CASpringAnimation animationWithKeyPath:property];
        spring.fromValue = from;
        spring.toValue = to;
        spring.mass = 1.0;
        spring.stiffness = 520.0;
        spring.damping = 34.0;
        spring.duration = duration;
        [layer addAnimation:spring forKey:key];
    } else {
        CABasicAnimation *animation = [CABasicAnimation animationWithKeyPath:property];
        animation.fromValue = from;
        animation.toValue = to;
        animation.duration = duration;
        animation.timingFunction = [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
        [layer addAnimation:animation forKey:key];
    }
}

@interface PBPopupButton : NSButton
@property(nonatomic, strong) NSImageView *glyphView;
@property(nonatomic, strong) NSTextField *labelView;
@property(nonatomic, strong) NSColor *foreground;
@property(nonatomic, strong) NSColor *hoverText;
@property(nonatomic) NSUInteger buttonIndex;
- (BOOL)prepareAtWindowPoint:(NSPoint)point entering:(BOOL)entering popupUnder:(BOOL)popupUnder;
- (void)applyVisualHovered:(BOOL)hovered pressed:(BOOL)pressed neighborOffset:(NSInteger)neighborOffset
                  duration:(CFTimeInterval)duration entering:(BOOL)entering popupUnder:(BOOL)popupUnder;
- (void)setInkPressed:(BOOL)pressed;
@end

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

- (void)applyVisualHovered:(BOOL)hovered pressed:(BOOL)pressed neighborOffset:(NSInteger)neighborOffset
                  duration:(CFTimeInterval)duration entering:(BOOL)entering popupUnder:(BOOL)popupUnder {
    BOOL isPressed = pressed && self.enabled;
    BOOL isSelected = self.enabled && (hovered || isPressed);
    BOOL motion = self.enabled && !PBReduceMotion();
    BOOL lifted = motion && hovered && !isPressed;
    BOOL neighborLift = motion && !hovered && !isPressed && neighborOffset != 0;
    BOOL appear = motion && entering && !isSelected;
    if (!motion || isPressed) duration = 0;

    NSColor *ink = isSelected ? _hoverText : _foreground;
    if (!self.enabled) ink = [ink colorWithAlphaComponent:0.40 * ink.alphaComponent];
    _glyphView.contentTintColor = ink;
    _labelView.textColor = ink;

    CALayer *glyph = _glyphView.layer;
    if (!glyph) return;
    CGFloat targetLift = lifted ? 1.5 : (neighborLift ? 0.45 : 0.0);
    CGFloat targetScale = lifted ? 1.09 : (neighborLift ? 1.025 : 1.0);
    CGFloat enterShift = popupUnder ? -1.5 : 1.5;
    if (appear) {
        CFTimeInterval delay = MIN(self.buttonIndex * 0.012, 0.072);
        CFTimeInterval localDuration = 0.145;
        NSValue *fromPose = PBGlyphPose(glyph, enterShift, 0.90);
        NSValue *toPose = PBGlyphPose(glyph, targetLift, targetScale);
        [glyph removeAnimationForKey:@"popbar.glyphPose"];
        [glyph removeAnimationForKey:@"popbar.glyphOpacity"];
        [glyph setValue:toPose forKey:@"transform"];
        [glyph setValue:@1.f forKey:@"opacity"];

        CABasicAnimation *poseAnim = [CABasicAnimation animationWithKeyPath:@"transform"];
        poseAnim.fromValue = fromPose;
        poseAnim.toValue = toPose;
        poseAnim.duration = localDuration;
        poseAnim.timingFunction = [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
        if (delay > 0) {
            poseAnim.beginTime = [glyph convertTime:CACurrentMediaTime() fromLayer:nil] + delay;
            poseAnim.fillMode = kCAFillModeBackwards;
        }
        [glyph addAnimation:poseAnim forKey:@"popbar.glyphPose"];

        CABasicAnimation *opAnim = [CABasicAnimation animationWithKeyPath:@"opacity"];
        opAnim.fromValue = @0.72f;
        opAnim.toValue = @1.f;
        opAnim.duration = localDuration;
        opAnim.timingFunction = [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
        if (delay > 0) {
            opAnim.beginTime = [glyph convertTime:CACurrentMediaTime() fromLayer:nil] + delay;
            opAnim.fillMode = kCAFillModeBackwards;
        }
        [glyph addAnimation:opAnim forKey:@"popbar.glyphOpacity"];
    } else {
        PBTransition(glyph, @"transform", @"popbar.glyphPose", nil,
                     PBGlyphPose(glyph, targetLift, targetScale),
                     duration, duration > 0);
        PBTransition(glyph, @"opacity", @"popbar.glyphOpacity", nil, @1.f, duration, NO);
    }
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
    PBPopupView *bar = (PBPopupView *)self.superview;
    if (pressed) [bar cancelSelectionStroke];
    [bar updateHoverForButton:(_hovered || pressed) ? self : nil
                       hovered:_hovered
                       pressed:pressed
                      animated:!pressed];
}

- (void)highlight:(BOOL)flag {
    [super highlight:flag];
    [self setInkPressed:flag];
}

- (void)mouseDown:(NSEvent *)event {
    if (!self.enabled) { [super mouseDown:event]; return; }
    _trackingMouse = YES;
    _hovered = [self containsWindowPoint:event.locationInWindow];
    [self setInkPressed:YES];
    [super mouseDown:event];
    [self setInkPressed:NO];
    _trackingMouse = NO;
}

- (BOOL)containsWindowPoint:(NSPoint)point {
    PBPopupView *bar = (PBPopupView *)self.superview;
    return self.enabled && NSPointInRect([self convertPoint:point fromView:nil], self.bounds) &&
           [bar containsPoint:[bar convertPoint:point fromView:nil]];
}

- (BOOL)prepareAtWindowPoint:(NSPoint)point entering:(BOOL)entering popupUnder:(BOOL)popupUnder {
    _hovered = [self containsWindowPoint:point];
    if (_hovered) {
        PBPopupView *bar = (PBPopupView *)self.superview;
        [bar updateHoverForButton:self hovered:YES pressed:NO animated:NO];
    }
    [self applyVisualHovered:_hovered pressed:NO neighborOffset:0
                    duration:0 entering:entering popupUnder:popupUnder];
    return _hovered;
}

- (void)setPointerHovered:(BOOL)hovered {
    if (_hovered == hovered) return;
    _hovered = hovered;
    PBPopupView *bar = (PBPopupView *)self.superview;
    if (hovered) [bar cancelSelectionStroke];
    if (hovered) {
        [bar updateHoverForButton:self hovered:YES pressed:_inkPressed animated:YES];
    } else if (bar.hoveredButton == self) {
        [bar updateHoverForButton:nil hovered:NO pressed:NO animated:YES];
    }
}
- (void)mouseEntered:(NSEvent *)event { [self setPointerHovered:[self containsWindowPoint:event.locationInWindow]]; }
- (void)mouseMoved:(NSEvent *)event { [self setPointerHovered:[self containsWindowPoint:event.locationInWindow]]; }
- (void)mouseExited:(NSEvent *)event { (void)event; [self setPointerHovered:NO]; }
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
    if (_materialMode == 2 && _fillColor) {
        [_fillColor setFill];
        [PBRoundedRect(self.bounds, _radius) fill];
    }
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
    if (_specularLayer) {
        CGFloat inset = MAX(radius, 4);
        CGFloat w = MAX(0, CGRectGetWidth(self.layer.bounds) - 2 * inset);
        _specularLayer.frame = CGRectMake(inset, CGRectGetHeight(self.layer.bounds) - line * 1.5, w, line);
    }
    if (_tintLayer) {
        _tintLayer.frame = self.layer.bounds;
    }
    if (_backdropView) {
        _backdropView.frame = self.bounds;
        _backdropView.maskImage = PBRoundedMaskImage(self.bounds.size, _radius);
    }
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
    CGFloat r = MIN(_radius, MIN(CGRectGetWidth(b), CGRectGetHeight(b)) / 2);
    if (r > inset) w = MIN(w, CGRectGetWidth(b) - 2 * (r - sqrt(inset * (2 * r - inset))));

    CALayer *stroke = [PBSelectionStroke layer];
    stroke.name = @"popbar.selectionStroke";
    stroke.bounds = CGRectMake(0, 0, w, h);
    BOOL placeAtBottom = !_popupUnder;
    CGFloat yPos = (host.contentsAreFlipped == placeAtBottom)
        ? CGRectGetMaxY(b) - inset - h / 2
        : CGRectGetMinY(b) + inset + h / 2;
    stroke.position = CGPointMake(CGRectGetMidX(b), yPos);
    stroke.backgroundColor = [color colorWithAlphaComponent:1].CGColor;
    stroke.cornerRadius = h / 2;
    stroke.zPosition = 2;
    stroke.opacity = 0;
    CABasicAnimation *grow = [CABasicAnimation animationWithKeyPath:@"bounds.size.width"];
    grow.fromValue = @(MIN(w, 8));
    grow.toValue = @(w);
    grow.duration = 0.125;
    grow.timingFunction = [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
    CAKeyframeAnimation *fade = [CAKeyframeAnimation animationWithKeyPath:@"opacity"];
    fade.values = @[@0.55, @0.55, @0];
    fade.keyTimes = @[@0, @0.5, @1];
    fade.duration = 0.175;

    __weak PBPopupView *owner = self;
    __weak CALayer *original = stroke;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    [CATransaction setCompletionBlock:^{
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

- (void)updateHoverForButton:(PBPopupButton *)button hovered:(BOOL)hovered pressed:(BOOL)pressed animated:(BOOL)animated {
    BOOL active = button != nil && button.enabled && (hovered || pressed);
    BOOL motion = animated && !PBReduceMotion();
    _hoveredButton = active ? button : nil;

    [CATransaction begin];
    [CATransaction setDisableActions:YES];

    if (_hoverPillLayer) {
        if (active) {
            NSRect targetRect = NSInsetRect(button.frame, MIN(2.5, NSWidth(button.frame) / 4.0), 3.0);
            CGPoint targetPos = CGPointMake(NSMidX(targetRect), NSMidY(targetRect));
            CGRect targetBounds = CGRectMake(0, 0, MAX(0, NSWidth(targetRect)), MAX(0, NSHeight(targetRect)));
            CGFloat targetScale = pressed ? 0.96 : 1.0;
            NSValue *targetTransform = [NSValue valueWithCATransform3D:CATransform3DMakeScale(targetScale, targetScale, 1)];
            CGFloat targetOpacity = pressed ? 0.86f : 1.0f;
            BOOL wasVisible = _pillVisible || (_hoverPillLayer.presentationLayer && _hoverPillLayer.presentationLayer.opacity > 0.05f);

            if (!motion || pressed) {
                [_hoverPillLayer removeAnimationForKey:@"popbar.pillPos"];
                [_hoverPillLayer removeAnimationForKey:@"popbar.pillBounds"];
                [_hoverPillLayer removeAnimationForKey:@"popbar.pillTransform"];
                [_hoverPillLayer removeAnimationForKey:@"popbar.pillOpacity"];
                _hoverPillLayer.position = targetPos;
                _hoverPillLayer.bounds = targetBounds;
                [_hoverPillLayer setValue:targetTransform forKey:@"transform"];
                _hoverPillLayer.opacity = targetOpacity;
            } else if (!wasVisible) {
                _hoverPillLayer.position = targetPos;
                _hoverPillLayer.bounds = targetBounds;
                PBTransition(_hoverPillLayer, @"transform", @"popbar.pillTransform",
                             [NSValue valueWithCATransform3D:PBCenteredScaleTransform(_hoverPillLayer, 0, 0.90)],
                             targetTransform, 0.16, YES);
                PBTransition(_hoverPillLayer, @"opacity", @"popbar.pillOpacity",
                             @0.0f, @(targetOpacity), 0.10, NO);
            } else {
                PBTransition(_hoverPillLayer, @"position", @"popbar.pillPos", nil,
                             [NSValue valueWithPoint:NSPointFromCGPoint(targetPos)], 0.20, YES);
                PBTransition(_hoverPillLayer, @"bounds", @"popbar.pillBounds", nil,
                             [NSValue valueWithRect:NSRectFromCGRect(targetBounds)], 0.20, YES);
                PBTransition(_hoverPillLayer, @"transform", @"popbar.pillTransform", nil,
                             targetTransform, 0.16, YES);
                PBTransition(_hoverPillLayer, @"opacity", @"popbar.pillOpacity", nil,
                             @(targetOpacity), 0.08, NO);
            }
            _pillVisible = YES;
        } else {
            _pillVisible = NO;
            CFTimeInterval fadeDur = motion ? 0.085 : 0.0;
            PBTransition(_hoverPillLayer, @"opacity", @"popbar.pillOpacity", nil, @0.0f, fadeDur, NO);
            PBTransition(_hoverPillLayer, @"transform", @"popbar.pillTransform", nil,
                         [NSValue valueWithCATransform3D:CATransform3DMakeScale(0.94, 0.94, 1)],
                         fadeDur, NO);
        }
    }

    NSUInteger hoveredIdx = active ? [_actionButtons indexOfObjectIdenticalTo:button] : NSNotFound;
    for (NSUInteger i = 0; i < _actionButtons.count; ++i) {
        PBPopupButton *btn = _actionButtons[i];
        BOOL isThis = (btn == button) && active;
        NSInteger neighbor = 0;
        if (active && hoveredIdx != NSNotFound && !pressed && !isThis && btn.enabled) {
            if (i + 1 == hoveredIdx || hoveredIdx + 1 == i) {
                neighbor = (i < hoveredIdx) ? -1 : 1;
            }
        }
        CFTimeInterval dur = motion ? (isThis ? 0.14 : 0.10) : 0.0;
        [btn applyVisualHovered:isThis pressed:(isThis && pressed) neighborOffset:neighbor
                       duration:dur entering:NO popupUnder:_popupUnder];
    }
    [CATransaction commit];
}

- (void)viewDidChangeBackingProperties {
    [super viewDidChangeBackingProperties];
    [self updateRim];
}
@end

@interface PBPopupPanel : NSPanel
@property(nonatomic) int32_t click;
@property(nonatomic) NSUInteger generation;
@property(nonatomic) void (*wake)(void *);
@property(nonatomic) void *wakeContext;
- (void)recordClick:(NSButton *)sender;
@end

@implementation PBPopupPanel
- (BOOL)canBecomeKeyWindow { return NO; }
- (BOOL)canBecomeMainWindow { return NO; }
- (NSRect)constrainFrameRect:(NSRect)frame toScreen:(NSScreen *)screen {
    (void)screen;
    return frame;
}

- (void)recordClick:(NSButton *)sender {
    if (_click < 0 && !self.ignoresMouseEvents && self.visible &&
        sender.enabled && sender.superview == self.contentView) {
        _click = (int32_t)sender.tag;
        if (_wake) _wake(_wakeContext);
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
    CGFloat inkWidth = [title sizeWithAttributes:@{NSFontAttributeName:font}].width;
    label.lineBreakMode = inkWidth <= width ? NSLineBreakByClipping : NSLineBreakByTruncatingTail;
    label.alignment = NSTextAlignmentCenter;
    [label setAccessibilityElement:NO];
    CGFloat height = ceil(label.fittingSize.height);
    NSEdgeInsets insets = label.alignmentRectInsets;
    label.frame = NSMakeRect(x - insets.left, centerY - height / 2,
                             width + insets.left + insets.right, height);
    return label;
}

static PBPopupView *PBMakeBar(PBPopupPanel *panel, NSSize size, const PBStyle *style,
                              const PBItem *items, size_t count) {
    PBPopupView *bar = [[PBPopupView alloc] initWithFrame:NSMakeRect(0, 0, size.width, size.height)];
    bar.wantsLayer = YES;
    bar.radius = isfinite(style->radius) ? MAX(0, style->radius) : 0;
    bar.materialMode = style->material_mode;
    bar.popupUnder = style->popup_under;
    bar.actionButtons = [NSMutableArray arrayWithCapacity:count];
    bar.layer.cornerRadius = bar.radius;
    bar.layer.cornerCurve = kCACornerCurveContinuous;
    bar.layer.masksToBounds = YES;

    NSColor *rawBg = PBColor(style->background);
    double opacity = isfinite(style->opacity) ? MAX(0.35, MIN(1.0, style->opacity)) : 0.96;
    if (style->material_mode == 2) {
        bar.fillColor = rawBg;
    } else {
        BOOL darkGlass = style->material_mode == 1;
        PBBackdropView *backdrop = [[PBBackdropView alloc] initWithFrame:bar.bounds];
        backdrop.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        backdrop.state = NSVisualEffectStateActive;
        backdrop.blendingMode = NSVisualEffectBlendingModeBehindWindow;
        backdrop.material = darkGlass ? NSVisualEffectMaterialHUDWindow : NSVisualEffectMaterialPopover;
        backdrop.appearance = [NSAppearance appearanceNamed:(darkGlass ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua)];
        [bar addSubview:backdrop];
        bar.backdropView = backdrop;

        CALayer *tint = [CALayer layer];
        tint.frame = bar.bounds;
        tint.backgroundColor = [rawBg colorWithAlphaComponent:opacity * (darkGlass ? 0.52 : 0.58)].CGColor;
        [bar.layer addSublayer:tint];
        bar.tintLayer = tint;
        bar.fillColor = NSColor.clearColor;
    }

    CALayer *specular = [CALayer layer];
    specular.backgroundColor = [NSColor colorWithWhite:1.0 alpha:(style->material_mode == 1 ? 0.14 : 0.42)].CGColor;
    specular.zPosition = 1;
    [bar.layer addSublayer:specular];
    bar.specularLayer = specular;

    bar.rimLayer = [CAShapeLayer layer];
    bar.rimLayer.fillColor = nil;
    bar.rimLayer.strokeColor = PBColor(style->border).CGColor;
    bar.rimLayer.zPosition = 2;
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

    CALayer *hoverPill = [CALayer layer];
    hoverPill.name = @"popbar.hoverPill";
    hoverPill.cornerRadius = MAX(3.0, bar.radius - 3.0);
    hoverPill.cornerCurve = kCACornerCurveContinuous;
    hoverPill.backgroundColor = hoverFill.CGColor;
    hoverPill.opacity = 0;
    [bar.layer addSublayer:hoverPill];
    bar.hoverPillLayer = hoverPill;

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
        button.buttonIndex = bar.actionButtons.count;
        button.toolTip = items[i].enabled ? title : [title stringByAppendingString:@" · 暂不可用"];
        [button setAccessibilityLabel:title];
        button.enabled = items[i].enabled != 0;
        button.tag = (NSInteger)i;
        button.target = panel;
        button.action = @selector(recordClick:);
        [button sendActionOn:NSEventMaskLeftMouseUp];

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
        [bar.actionButtons addObject:button];
        left += width;
    }
    return bar;
}

static void PBResetPanelAlpha(PBPopupPanel *panel) {
    [NSAnimationContext beginGrouping];
    NSAnimationContext.currentContext.duration = 0;
    panel.animator.alphaValue = 1.0;
    [NSAnimationContext endGrouping];
    panel.alphaValue = 1.0;
}

static void PBHideNow(PBPopupPanel *panel) {
    NSUInteger generation = ++panel.generation;
    panel.click = -1;
    panel.ignoresMouseEvents = YES;
    [panel orderOut:nil];
    PBResetPanelAlpha(panel);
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

void pb_panel_set_wake(void *handle, void (*wake)(void *), void *context) {
    if (!handle) return;
    PBPopupPanel *panel = (__bridge PBPopupPanel *)handle;
    panel.wake = wake;
    panel.wakeContext = context;
}

void pb_panel_destroy(void *handle) {
    @autoreleasepool {
        PBPopupPanel *panel = (__bridge_transfer PBPopupPanel *)handle;
        panel.wake = NULL;
        panel.wakeContext = NULL;
        PBHideNow(panel);
        [panel close];
    }
}

void pb_panel_hide(void *handle) {
    @autoreleasepool { PBHideNow((__bridge PBPopupPanel *)handle); }
}

void pb_panel_dismiss(void *handle) {
    if (!handle) return;
    @autoreleasepool {
        PBPopupPanel *panel = (__bridge PBPopupPanel *)handle;
        if (!panel.visible || PBReduceMotion()) {
            PBHideNow(panel);
            return;
        }
        NSUInteger generation = ++panel.generation;
        panel.click = -1;
        panel.ignoresMouseEvents = YES;
        CALayer *barLayer = panel.contentView.layer;
        if (barLayer) {
            PBTransition(barLayer, @"transform", @"popbar.panelScale", nil,
                         [NSValue valueWithCATransform3D:PBCenteredScaleTransform(barLayer, 0, 0.96)],
                         0.095, NO);
        }
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *context) {
            context.duration = 0.095;
            context.timingFunction = [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
            panel.animator.alphaValue = 0.0;
        } completionHandler:^{
            if (panel.generation == generation) {
                [panel orderOut:nil];
                if (panel.generation == generation) {
                    panel.contentView = nil;
                    panel.alphaValue = 1.0;
                }
            }
        }];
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
        BOOL entering = !panel.visible || panel.alphaValue < 0.99;
        BOOL passive = style->passive != 0;
        NSUInteger generation = ++panel.generation;
        PBResetPanelAlpha(panel);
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
            BOOL hasEnabled = NO, initiallyHovered = NO;
            [CATransaction begin];
            [panel displayIfNeeded];
            if (panel.generation != generation) { [CATransaction commit]; return; }
            NSPoint pointer = panel.mouseLocationOutsideOfEventStream;
            for (PBPopupButton *button in bar.actionButtons) {
                if (button.enabled) hasEnabled = YES;
                if ([button prepareAtWindowPoint:pointer entering:entering popupUnder:(style->popup_under != 0)]) {
                    initiallyHovered = YES;
                }
            }
            if (entering && hasEnabled && !initiallyHovered && !PBReduceMotion()) {
                [bar showSelectionStrokeWithColor:PBColor(style->foreground)];
            }
            [CATransaction commit];
        }
        if (panel.generation != generation) return;
        panel.ignoresMouseEvents = passive;
        [panel orderFrontRegardless];
        if (panel.generation != generation) return;
        [panel displayIfNeeded];
        if (panel.generation != generation) return;
        if (entering && !PBReduceMotion() && bar.layer) {
            [CATransaction begin];
            [CATransaction setDisableActions:YES];
            CALayer *layer = bar.layer;
            NSValue *rest = [NSValue valueWithCATransform3D:CATransform3DIdentity];
            [layer setValue:rest forKey:@"transform"];
            layer.opacity = 1.0;
            CASpringAnimation *scale = [CASpringAnimation animationWithKeyPath:@"transform"];
            scale.fromValue = [NSValue valueWithCATransform3D:PBCenteredScaleTransform(layer, 0, 0.93)];
            scale.toValue = rest;
            scale.mass = 1.0;
            scale.stiffness = 460.0;
            scale.damping = 30.0;
            scale.duration = scale.settlingDuration;
            [layer addAnimation:scale forKey:@"popbar.panelEnterScale"];
            CABasicAnimation *fade = [CABasicAnimation animationWithKeyPath:@"opacity"];
            fade.fromValue = @0.0f;
            fade.toValue = @1.0f;
            fade.duration = 0.095;
            fade.timingFunction = [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
            [layer addAnimation:fade forKey:@"popbar.panelEnterOpacity"];
            [CATransaction commit];
        }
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
