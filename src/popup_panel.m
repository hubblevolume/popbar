#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#include <math.h>
#include "glass.h"
#import "bar_lens.h"
#include "popup_panel.h"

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

@class PBPopupButton;

// How long the pointer rests on an item before its second row opens.
static const CFTimeInterval PBSettleTime = 0.13;
// Once round the edge; the preview in bar.rs takes as long.
static const CFTimeInterval PBGlowTime = 1.5;
static const CGFloat PBGlowSide = 100;

@interface PBPopupView : NSView
@property(nonatomic, strong) PBBackdropView *backdropView;
@property(nonatomic, strong) CALayer *tintLayer;
@property(nonatomic, strong) CALayer *glow;
@property(nonatomic, strong) CALayer *specularLayer;
@property(nonatomic, strong) CALayer *hoverPillLayer;
@property(nonatomic, strong) NSColor *fillColor;
@property(nonatomic, strong) CAShapeLayer *rimLayer;
@property(nonatomic, strong) NSMutableArray<PBPopupButton *> *actionButtons;
@property(nonatomic, weak) PBPopupButton *hoveredButton;
@property(nonatomic) BOOL pillVisible;
@property(nonatomic) CGFloat radius;
@property(nonatomic) uint32_t materialMode;
@property(nonatomic, strong) PBLens *lens;
@property(nonatomic) CGFloat pointerX;
@property(nonatomic) CGFloat swell; // hover size of an icon that stays inside the glass
@property(nonatomic, weak) PBPopupButton *heldButton;
@property(nonatomic) BOOL down; // the bar grows downwards, away from the text above it
@property(nonatomic, strong) CALayer *tick;
@property(nonatomic) CGFloat tickHome;
// The outer part of a second row, which shows what a command would do.
@property(nonatomic) CGFloat rowHeight;
@property(nonatomic, strong) NSTextField *detailView;
@property(nonatomic, strong) CALayer *detailLine;
- (void)showDetail:(NSString *)detail;
- (BOOL)containsPoint:(NSPoint)point;
- (void)updateRim;
- (void)updateHoverForButton:(PBPopupButton *)button hovered:(BOOL)hovered pressed:(BOOL)pressed animated:(BOOL)animated;
@end

static NSValue *PBGlyphPose(CALayer *glyph, CGFloat lift, CGFloat scale) {
    return [NSValue valueWithCATransform3D:PBCenteredScaleTransform(glyph, lift, scale)];
}

static const CGFloat PBSpringStiffness = 520.0, PBSpringDamping = 34.0;

// Components a moving value travels through; transforms are small enough to skip.
static BOOL PBVector(id value, CGFloat out[2]) {
    if (![value isKindOfClass:NSValue.class]) return NO;
    const char *type = [value objCType];
    if (strcmp(type, @encode(CGPoint)) == 0) {
        NSPoint p = [value pointValue];
        out[0] = p.x; out[1] = p.y;
        return YES;
    }
    if (strcmp(type, @encode(CGRect)) == 0) {
        NSSize size = [value rectValue].size;
        out[0] = size.width; out[1] = size.height;
        return YES;
    }
    return NO;
}

// Speed of a running spring, re-expressed for a new journey (from -> to) in Core
// Animation's unit: fractions of the remaining distance per second. Without it every
// retarget would stop the pill dead before it sets off again.
static CGFloat PBCarriedVelocity(CALayer *layer, CAAnimation *running, id from, id to) {
    if (![running isKindOfClass:CASpringAnimation.class]) return 0;
    CASpringAnimation *spring = (CASpringAnimation *)running;
    CGFloat a[2], b[2], c[2], d[2];
    if (!PBVector(spring.fromValue, a) || !PBVector(spring.toValue, b) ||
        !PBVector(from, c) || !PBVector(to, d)) return 0;
    CGFloat dx = d[0] - c[0], dy = d[1] - c[1], length = dx * dx + dy * dy;
    if (length < 0.25) return 0;
    CFTimeInterval t = spring.beginTime > 0
        ? MAX(0, [layer convertTime:CACurrentMediaTime() fromLayer:nil] - spring.beginTime) : 0;
    CGFloat decay = spring.damping / (2 * spring.mass);
    CGFloat ringing = spring.stiffness / spring.mass - decay * decay;
    if (ringing <= 0) return 0;
    CGFloat w = sqrt(ringing), v0 = spring.initialVelocity;
    CGFloat rate = exp(-decay * t) *
        (v0 * cos(w * t) + (decay * (decay - v0) / w + w) * sin(w * t));
    CGFloat along = rate * ((b[0] - a[0]) * dx + (b[1] - a[1]) * dy) / length;
    return isfinite(along) ? MAX(-40, MIN(40, along)) : 0;
}

// Called with implicit actions disabled. One animation owns each property;
// always install its final model value so detaching a bar needs no cleanup.
// A spring runs until it has settled: `duration` only times the eased fades.
static void PBTransition(CALayer *layer, NSString *property, NSString *key,
                         id from, id to, CFTimeInterval duration, BOOL springy) {
    if (!layer) return;
    CAAnimation *active = [layer animationForKey:key];
    BOOL retarget = active != nil && !from;
    if (duration > 0 && !from) {
        id fallback = [active isKindOfClass:CABasicAnimation.class]
            ? ((CABasicAnimation *)active).fromValue : nil;
        from = active ? ([layer.presentationLayer valueForKey:property] ?: fallback)
                      : [layer valueForKey:property];
    }
    // Same destination: let the running spring finish instead of restarting it.
    if (duration > 0 && springy && retarget &&
        [active isKindOfClass:CASpringAnimation.class] &&
        [((CASpringAnimation *)active).toValue isEqual:to]) {
        [layer setValue:to forKey:property];
        return;
    }
    CGFloat velocity = springy && retarget ? PBCarriedVelocity(layer, active, from, to) : 0;
    [layer removeAnimationForKey:key];
    [layer setValue:to forKey:property];
    if (duration <= 0 || [from isEqual:to]) return;
    if (springy) {
        CASpringAnimation *spring = [CASpringAnimation animationWithKeyPath:property];
        spring.fromValue = from;
        spring.toValue = to;
        spring.mass = 1.0;
        spring.stiffness = PBSpringStiffness;
        spring.damping = PBSpringDamping;
        spring.initialVelocity = velocity;
        spring.duration = spring.settlingDuration;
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
@property(nonatomic, copy) NSString *detail;
- (void)setPointerHovered:(BOOL)hovered;
- (void)prepareAtWindowPoint:(NSPoint)point;
- (void)applyVisualHovered:(BOOL)hovered pressed:(BOOL)pressed duration:(CFTimeInterval)duration;
- (void)setInkPressed:(BOOL)pressed;
@end

// Takes the clicks on the part of a swollen icon that has left the glass, and nothing else.
@interface PBCatcher : NSPanel
- (void)standOver:(PBPopupButton *)button rise:(CGFloat)rise;
@end
@interface PBCatcherView : NSView
@property(nonatomic, weak) PBPopupButton *button;
@end

@interface PBPopupPanel : NSPanel
@property(nonatomic) int32_t click;
@property(nonatomic) int32_t settled;
@property(nonatomic) NSUInteger generation;
@property(nonatomic, copy) NSString *signature; // the commands or words on show
@property(nonatomic) void (*wake)(void *);
@property(nonatomic) void *wakeContext;
@property(nonatomic, strong) PBCatcher *catcher;
@property(nonatomic, readonly) NSRect restingFrame;
- (void)recordClick:(NSButton *)sender;
- (void)pointer:(NSPoint)at on:(PBPopupButton *)button entered:(BOOL)entered;
- (void)pointerLeft:(PBPopupButton *)button;
- (void)forgetPointer;
- (void)glideTo:(NSRect)target seconds:(CFTimeInterval)seconds;
- (void)clearMotion;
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

- (void)applyVisualHovered:(BOOL)hovered pressed:(BOOL)pressed duration:(CFTimeInterval)duration {
    BOOL isPressed = pressed && self.enabled;
    BOOL isSelected = self.enabled && (hovered || isPressed);
    BOOL motion = self.enabled && !PBReduceMotion();
    BOOL lifted = motion && hovered && !isPressed;
    if (!motion || isPressed) duration = 0;

    NSColor *ink = isSelected ? _hoverText : _foreground;
    if (!self.enabled) ink = [ink colorWithAlphaComponent:0.40 * ink.alphaComponent];
    _glyphView.contentTintColor = ink;
    _labelView.textColor = ink;

    CALayer *glyph = _glyphView.layer;
    if (!glyph) return;
    PBTransition(glyph, @"transform", @"popbar.glyphPose", nil,
                 PBGlyphPose(glyph, lifted ? 1.0 : 0.0, lifted ? ((PBPopupView *)self.superview).swell : 1.0),
                 duration, YES);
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
    // A second row opens under the pointer, where the second half of a double click would
    // choose a command nobody has read yet.
    if (event.clickCount > 1) return;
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

- (void)prepareAtWindowPoint:(NSPoint)point {
    _hovered = [self containsWindowPoint:point];
    if (_hovered) {
        PBPopupView *bar = (PBPopupView *)self.superview;
        [bar updateHoverForButton:self hovered:YES pressed:NO animated:NO];
    }
    [self applyVisualHovered:_hovered pressed:NO duration:0];
}

- (void)setPointerHovered:(BOOL)hovered {
    if (_hovered == hovered) return;
    _hovered = hovered;
    PBPopupView *bar = (PBPopupView *)self.superview;
    if (hovered) {
        [bar updateHoverForButton:self hovered:YES pressed:_inkPressed animated:YES];
    } else if (bar.hoveredButton == self) {
        [bar updateHoverForButton:nil hovered:NO pressed:NO animated:YES];
    }
}
- (void)pointerAt:(NSEvent *)event {
    BOOL inside = [self containsWindowPoint:event.locationInWindow];
    if (inside) ((PBPopupView *)self.superview).pointerX = event.locationInWindow.x;
    BOOL entered = inside && !_hovered, left = !inside && _hovered;
    [self setPointerHovered:inside];
    PBPopupPanel *panel = (PBPopupPanel *)self.window;
    if (![panel isKindOfClass:PBPopupPanel.class]) return;
    if (inside) [panel pointer:event.locationInWindow on:self entered:entered];
    else if (left) [panel pointerLeft:self];
}
- (void)mouseEntered:(NSEvent *)event { [self pointerAt:event]; }
- (void)mouseMoved:(NSEvent *)event { [self pointerAt:event]; }
- (void)mouseExited:(NSEvent *)event {
    (void)event;
    [self setPointerHovered:NO];
    PBPopupPanel *panel = (PBPopupPanel *)self.window;
    if ([panel isKindOfClass:PBPopupPanel.class]) [panel pointerLeft:self];
}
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
    if (_glow) {
        CGRect whole = self.layer.bounds;
        _glow.frame = _glow.mask.frame = whole;
        for (CAShapeLayer *stroke in _glow.mask.sublayers) {
            stroke.frame = whole;
            stroke.path = path;
        }
        // The light turns in a square that is stretched to the bar, so it also covers a long
        // edge at an even pace.
        CALayer *square = _glow.sublayers.firstObject;
        square.position = CGPointMake(CGRectGetMidX(whole), CGRectGetMidY(whole));
        square.transform = CATransform3DMakeScale(whole.size.width / PBGlowSide, whole.size.height / PBGlowSide, 1);
    }
    if (_backdropView) {
        _backdropView.frame = self.bounds;
        if (!_backdropView.maskImage) _backdropView.maskImage = PBStretchingMaskImage(_radius);
    }
    if (_tick) _tick.position = CGPointMake(NSMidX(self.bounds) - _tickHome, 0);
    if (_detailLine) {
        CGFloat y = _down ? NSHeight(self.bounds) - _rowHeight : _rowHeight;
        _detailLine.frame = CGRectMake(12, y - line / 2, MAX(0, NSWidth(self.bounds) - 24), line);
    }
    [CATransaction commit];
    if (path) CGPathRelease(path);
}

- (void)addGlow:(const uint32_t *)rgba count:(NSUInteger)count {
    if (count < 2) return;
    _glow = [CALayer layer];
    _glow.name = @"popbar.glow";
    _glow.opacity = 0;
    _glow.zPosition = 2.5;
    CALayer *mask = [CALayer layer];
    // A crisp line that fades off into the glass.
    const CGFloat widths[] = {1.75, 3, 4.5, 6, 7.5, 9}, strengths[] = {1, 0.09, 0.07, 0.05, 0.04, 0.03};
    for (int i = 0; i < 6; ++i) {
        CAShapeLayer *stroke = [CAShapeLayer layer];
        stroke.fillColor = nil;
        stroke.strokeColor = NSColor.blackColor.CGColor;
        stroke.lineWidth = widths[i];
        stroke.opacity = strengths[i];
        [mask addSublayer:stroke];
    }
    _glow.mask = mask;
    CALayer *square = [CALayer layer];
    square.bounds = CGRectMake(0, 0, PBGlowSide, PBGlowSide);
    CAGradientLayer *light = [CAGradientLayer layer];
    light.name = @"popbar.glowLight";
    light.type = kCAGradientLayerConic;
    light.startPoint = CGPointMake(0.5, 0.5);
    light.endPoint = CGPointMake(0.5, 0);
    // Wide enough to reach the corners however far it has turned.
    light.bounds = CGRectMake(0, 0, PBGlowSide * 1.5, PBGlowSide * 1.5);
    light.position = CGPointMake(PBGlowSide / 2, PBGlowSide / 2);
    NSMutableArray *colors = [NSMutableArray array], *stops = [NSMutableArray array];
    const CGFloat tail = 0.45;
    [colors addObject:(id)[PBColor(rgba[0]) colorWithAlphaComponent:0].CGColor];
    [stops addObject:@0];
    for (NSUInteger i = 0; i < count; ++i) {
        [colors addObject:(id)PBColor(rgba[i]).CGColor];
        [stops addObject:@(tail * (0.25 + 0.75 * i / (count - 1)))];
    }
    id clear = (id)[PBColor(rgba[count - 1]) colorWithAlphaComponent:0].CGColor;
    [colors addObjectsFromArray:@[clear, clear]];
    [stops addObjectsFromArray:@[@(tail + 0.02), @1]];
    // The gradient runs against the clock and the light with it, so the head comes first.
    NSMutableArray *backwards = [NSMutableArray array];
    for (NSNumber *stop in stops.reverseObjectEnumerator) [backwards addObject:@(1 - stop.doubleValue)];
    light.colors = colors.reverseObjectEnumerator.allObjects;
    light.locations = backwards;
    [square addSublayer:light];
    [_glow addSublayer:square];
    [self.layer addSublayer:_glow];
}

// Once round, and then nothing is left running.
- (void)runGlow {
    if (!_glow || PBReduceMotion()) return;
    CGFloat w = MAX(1, NSWidth(self.bounds)), h = MAX(1, NSHeight(self.bounds));
    enum { steps = 72 };
    const double turns = 1.15;
    // Between an even turn, which dawdles at the short ends, and an even pace along the edge,
    // which flashes past them.
    double spent[steps + 1], edge[steps + 1];
    edge[0] = 0;
    CGPoint last = CGPointZero;
    for (int i = 0; i <= steps; ++i) {
        double angle = 2 * M_PI * turns * i / steps, s = sin(angle), c = cos(angle), far = MAX(fabs(s), fabs(c));
        CGPoint at = CGPointMake(w / 2 * s / far, h / 2 * c / far);
        if (i) edge[i] = edge[i - 1] + hypot(at.x - last.x, at.y - last.y);
        last = at;
    }
    NSMutableArray *angles = [NSMutableArray array], *times = [NSMutableArray array];
    for (int i = 0; i <= steps; ++i) {
        spent[i] = 0.5 * i / steps + 0.5 * edge[i] / edge[steps];
        [angles addObject:@(-2 * M_PI * turns * i / steps)];
        [times addObject:@(spent[i])];
    }
    CAKeyframeAnimation *turn = [CAKeyframeAnimation animationWithKeyPath:@"transform.rotation.z"];
    turn.values = angles;
    turn.keyTimes = times;
    turn.duration = PBGlowTime;
    [_glow.sublayers.firstObject.sublayers.firstObject addAnimation:turn forKey:@"popbar.glowTurn"];
    CAKeyframeAnimation *show = [CAKeyframeAnimation animationWithKeyPath:@"opacity"];
    show.values = @[@0, @1, @1, @0];
    show.keyTimes = @[@0, @0.1, @0.78, @1];
    show.duration = PBGlowTime;
    [_glow addAnimation:show forKey:@"popbar.glowShow"];
    // AppKit may keep a finished animation until something else moves. This leaves nothing.
    __weak PBPopupView *weak = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)((PBGlowTime + 0.1) * NSEC_PER_SEC)),
                   dispatch_get_main_queue(), ^{
        [weak.glow removeFromSuperlayer];
        weak.glow = nil;
    });
}

- (void)setFrameSize:(NSSize)size {
    CGFloat grown = size.height - NSHeight(self.frame);
    [super setFrameSize:size];
    if (!_rimLayer) return;
    // The row stays at the edge it grew from, and so does its highlight.
    if (_down && grown != 0 && _hoverPillLayer) {
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        CGPoint at = _hoverPillLayer.position;
        _hoverPillLayer.position = CGPointMake(at.x, at.y + grown);
        [_hoverPillLayer removeAnimationForKey:@"popbar.pillPos"];
        [CATransaction commit];
    }
    [self updateRim];
}

- (void)showDetail:(NSString *)detail {
    PBPopupPanel *panel = (PBPopupPanel *)self.window;
    if (!detail.length || !_detailView || ![panel isKindOfClass:PBPopupPanel.class] ||
        [_detailView.stringValue isEqualToString:detail]) return;
    if (_detailView.stringValue.length && !PBReduceMotion()) {
        CATransition *fade = [CATransition animation];
        fade.type = kCATransitionFade;
        fade.duration = 0.12;
        [_detailView.layer addAnimation:fade forKey:@"popbar.detail"];
    }
    _detailView.stringValue = detail;
    _detailLine.opacity = 1;
    CGFloat width = NSWidth(self.bounds) - 24;
    CGFloat line = ceil([@"字" sizeWithAttributes:@{NSFontAttributeName: _detailView.font}].height);
    CGFloat text = MIN(ceil([_detailView.cell cellSizeForBounds:NSMakeRect(0, 0, width, 1e4)].height), 3 * line + 2);
    CGFloat height = _rowHeight + text + 14;
    _detailView.frame = NSMakeRect(12, _down ? NSHeight(self.bounds) - _rowHeight - 7 - text : _rowHeight + 7, width, text);
    NSRect frame = panel.restingFrame;
    if (_down) frame.origin.y = NSMaxY(frame) - height;
    frame.size.height = height;
    [panel glideTo:frame seconds:0.16];
}

- (void)updateHoverForButton:(PBPopupButton *)button hovered:(BOOL)hovered pressed:(BOOL)pressed animated:(BOOL)animated {
    // While a second row is open, the item it belongs to stays lit.
    if (!button && _heldButton) { button = _heldButton; hovered = YES; }
    BOOL active = button != nil && button.enabled && (hovered || pressed);
    BOOL motion = animated && !PBReduceMotion();
    _hoveredButton = active ? button : nil;
    if (active && hovered && animated) [self showDetail:button.detail];
    if (_lens && !PBReduceMotion() && self.window) {
        NSInteger index = active ? (NSInteger)[_actionButtons indexOfObject:button] : -1;
        CGFloat x = active && button == _heldButton && !NSPointInRect(NSMakePoint(_pointerX, NSMidY(button.frame)), button.frame)
            ? NSMidX(button.frame) : _pointerX;
        [_lens pointAt:x index:index pressed:pressed quiet:button == _heldButton over:self.window];
        PBPopupPanel *panel = (PBPopupPanel *)self.window;
        if (active && [panel isKindOfClass:PBPopupPanel.class]) [panel.catcher standOver:button rise:_lens.rise];
        for (PBPopupButton *each in _actionButtons) [each applyVisualHovered:NO pressed:NO duration:0];
        return;
    }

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
                // It reappears in place: a glide left over from before it faded must not
                // carry it on towards the old button.
                [_hoverPillLayer removeAnimationForKey:@"popbar.pillPos"];
                [_hoverPillLayer removeAnimationForKey:@"popbar.pillBounds"];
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

    for (PBPopupButton *btn in _actionButtons) {
        BOOL isThis = (btn == button) && active;
        [btn applyVisualHovered:isThis pressed:(isThis && pressed) duration:motion ? 0.14 : 0.0];
    }
    [CATransaction commit];
}

- (void)viewDidChangeBackingProperties {
    [super viewDidChangeBackingProperties];
    [self updateRim];
}
@end

@implementation PBCatcher
- (instancetype)init {
    if (!(self = [super initWithContentRect:NSMakeRect(0, 0, 1, 1)
        styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
          backing:NSBackingStoreBuffered defer:YES])) return nil;
    self.releasedWhenClosed = NO;
    self.opaque = NO;
    // Not quite clear: a fully clear window lets clicks through.
    self.backgroundColor = [NSColor colorWithWhite:0.5 alpha:0.004];
    self.hasShadow = NO;
    self.ignoresMouseEvents = NO;
    self.hidesOnDeactivate = NO;
    self.acceptsMouseMovedEvents = YES;
    self.animationBehavior = NSWindowAnimationBehaviorNone;
    [self setAccessibilityElement:NO];
    PBCatcherView *view = [[PBCatcherView alloc] initWithFrame:NSMakeRect(0, 0, 1, 1)];
    self.contentView = view;
    return self;
}
- (BOOL)canBecomeKeyWindow { return NO; }
- (BOOL)canBecomeMainWindow { return NO; }
- (NSRect)constrainFrameRect:(NSRect)frame toScreen:(NSScreen *)screen { (void)screen; return frame; }
- (void)standOver:(PBPopupButton *)button rise:(CGFloat)rise {
    PBPopupView *bar = (PBPopupView *)button.superview;
    NSRect slot = [button.window convertRectToScreen:[button convertRect:button.bounds toView:nil]];
    slot.origin.y = bar.down ? NSMinY(slot) - rise : NSMaxY(slot);
    slot.size.height = rise;
    ((PBCatcherView *)self.contentView).button = button;
    self.level = button.window.level;
    self.collectionBehavior = button.window.collectionBehavior;
    if (!NSEqualRects(self.frame, slot)) [self setFrame:slot display:NO];
    if (!self.visible) [self orderFrontRegardless];
}
@end

@implementation PBCatcherView {
    NSTrackingArea *_tracking;
}
- (BOOL)acceptsFirstMouse:(NSEvent *)event { (void)event; return YES; }
- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    if (_tracking) return;
    _tracking = [[NSTrackingArea alloc] initWithRect:NSZeroRect
        options:NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved | NSTrackingActiveAlways | NSTrackingInVisibleRect
        owner:self userInfo:nil];
    [self addTrackingArea:_tracking];
}
- (void)follow:(NSEvent *)event {
    PBPopupView *bar = (PBPopupView *)_button.superview;
    if (!bar.window) return;
    bar.pointerX = NSMinX(self.window.frame) + event.locationInWindow.x - NSMinX(bar.window.frame);
    [_button setPointerHovered:YES];
    [bar updateHoverForButton:_button hovered:YES pressed:NO animated:YES];
}
- (void)mouseEntered:(NSEvent *)event { [self follow:event]; }
- (void)mouseMoved:(NSEvent *)event { [self follow:event]; }
- (void)mouseExited:(NSEvent *)event {
    (void)event;
    [_button setPointerHovered:NO];
}
- (void)mouseDown:(NSEvent *)event {
    if (event.clickCount == 1) [_button setInkPressed:YES];
}
- (void)mouseUp:(NSEvent *)event {
    PBPopupButton *button = _button;
    if (!button || event.clickCount > 1) return;
    [button setInkPressed:NO];
    NSPoint at = [self convertPoint:event.locationInWindow fromView:nil];
    NSRect reach = self.bounds;
    // Letting go on the button itself counts as well.
    BOOL down = ((PBPopupView *)button.superview).down;
    reach.size.height += NSHeight(button.frame);
    if (!down) reach.origin.y -= NSHeight(button.frame);
    if (NSPointInRect(at, reach)) [(PBPopupPanel *)button.window recordClick:button];
}
@end
@implementation PBPopupPanel {
    NSTimer *_settling, *_gliding;
    NSRect _glideTarget;
    NSPoint _lastPointer;
}
- (BOOL)canBecomeKeyWindow { return NO; }
- (BOOL)canBecomeMainWindow { return NO; }
- (NSRect)constrainFrameRect:(NSRect)frame toScreen:(NSScreen *)screen {
    (void)screen;
    return frame;
}

// Report the item the pointer rests on. Passing over an item on the way to another, or to an
// open second row, is no visit: moving outwards starts the wait again.
- (void)pointer:(NSPoint)at on:(PBPopupButton *)button entered:(BOOL)entered {
    PBPopupView *bar = (PBPopupView *)button.superview;
    CGFloat outward = (at.y - _lastPointer.y) * (bar.down ? -1 : 1);
    BOOL leaving = bar.heldButton && bar.heldButton != button && outward > 0 &&
        outward > 0.3 * fabs(at.x - _lastPointer.x);
    _lastPointer = at;
    if (!entered && !(leaving && _settling)) return;
    [_settling invalidate];
    __weak PBPopupPanel *weak = self;
    __weak PBPopupButton *item = button;
    _settling = [NSTimer timerWithTimeInterval:PBSettleTime repeats:NO block:^(NSTimer *timer) {
        PBPopupPanel *panel = weak;
        PBPopupButton *settled = item;
        if (!panel || panel->_settling != timer) return;
        panel->_settling = nil;
        if (!panel.visible || !settled || settled.superview != panel.contentView) return;
        panel.settled = (int32_t)settled.tag;
        if (panel.wake) panel.wake(panel.wakeContext);
    }];
    [NSRunLoop.mainRunLoop addTimer:_settling forMode:NSRunLoopCommonModes];
}

- (void)pointerLeft:(PBPopupButton *)button {
    // Another button may already have taken over.
    PBPopupView *bar = (PBPopupView *)button.superview;
    if (bar.hoveredButton && bar.hoveredButton != button && bar.hoveredButton != bar.heldButton) return;
    [self forgetPointer];
}

- (void)forgetPointer {
    [_settling invalidate];
    _settling = nil;
}

- (NSRect)restingFrame { return _gliding ? _glideTarget : self.frame; }

- (void)stopGliding {
    [_gliding invalidate];
    _gliding = nil;
}

- (void)clearMotion {
    [self forgetPointer];
    [self stopGliding];
    PBPopupView *bar = (PBPopupView *)self.contentView;
    if ([bar isKindOfClass:PBPopupView.class]) [bar.lens stop];
    [_catcher orderOut:nil];
}

// Change the real size of the glass, not a scaled picture of it.
- (void)glideTo:(NSRect)target seconds:(CFTimeInterval)seconds {
    [self stopGliding];
    if (NSEqualRects(self.frame, target)) return;
    if (PBReduceMotion() || seconds <= 0) {
        [self setFrame:target display:YES];
        [self invalidateShadow];
        return;
    }
    NSRect from = self.frame;
    CFTimeInterval start = CACurrentMediaTime();
    _glideTarget = target;
    __weak PBPopupPanel *weak = self;
    _gliding = [NSTimer timerWithTimeInterval:1.0 / 120 repeats:YES block:^(NSTimer *timer) {
        PBPopupPanel *panel = weak;
        if (!panel || panel->_gliding != timer) { [timer invalidate]; return; }
        CGFloat t = MIN(1, (CACurrentMediaTime() - start) / seconds), left = 1 - t;
        CGFloat k = 1 - left * left * left;
        NSRect now = NSMakeRect(NSMinX(from) + (NSMinX(target) - NSMinX(from)) * k,
                                NSMinY(from) + (NSMinY(target) - NSMinY(from)) * k,
                                NSWidth(from) + (NSWidth(target) - NSWidth(from)) * k,
                                NSHeight(from) + (NSHeight(target) - NSHeight(from)) * k);
        if (t >= 1) { [panel stopGliding]; now = target; }
        [panel setFrame:now display:YES];
        [panel invalidateShadow];
    }];
    [NSRunLoop.mainRunLoop addTimer:_gliding forMode:NSRunLoopCommonModes];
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
    // The cell keeps this much free on either side. In a frame as wide as the words, they
    // would start late and look off centre.
    const CGFloat cell = 2;
    label.frame = NSMakeRect(x - insets.left - cell, centerY - height / 2,
                             width + insets.left + insets.right + 2 * cell, height);
    return label;
}

static PBPopupView *PBMakeBar(PBPopupPanel *panel, NSSize size, const PBStyle *style,
                              const PBItem *items, size_t count) {
    PBPopupView *bar = [[PBPopupView alloc] initWithFrame:NSMakeRect(0, 0, size.width, size.height)];
    bar.wantsLayer = YES;
    bar.radius = isfinite(style->radius) ? MAX(0, style->radius) : 0;
    bar.materialMode = style->material_mode;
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
        backdrop.wantsLayer = YES;
        [bar addSubview:backdrop];
        // AppKit keeps the layers of subviews after ours. Without this the blur would cover
        // the tint and the highlight.
        backdrop.layer.zPosition = -1;
        bar.backdropView = backdrop;

        // Thinner towards the top, where light would enter the glass.
        CAGradientLayer *tint = [CAGradientLayer layer];
        tint.frame = bar.bounds;
        CGFloat body = opacity * (darkGlass ? 0.52 : 0.58);
        tint.colors = @[(id)[rawBg colorWithAlphaComponent:MIN(1, body * 1.10)].CGColor,
                        (id)[rawBg colorWithAlphaComponent:body * 0.86].CGColor];
        tint.startPoint = CGPointMake(0.5, 0);
        tint.endPoint = CGPointMake(0.5, 1);
        [bar.layer addSublayer:tint];
        bar.tintLayer = tint;
        bar.fillColor = NSColor.clearColor;
    }

    // The highlight fades out before the corners instead of stopping short of them.
    CAGradientLayer *specular = [CAGradientLayer layer];
    NSColor *shine = [NSColor colorWithWhite:1.0 alpha:(style->material_mode == 1 ? 0.34 : 0.60)];
    id clear = (id)[shine colorWithAlphaComponent:0].CGColor;
    specular.colors = @[clear, (id)shine.CGColor, (id)shine.CGColor, clear];
    specular.locations = @[@0, @0.22, @0.6, @1];
    specular.startPoint = CGPointMake(0, 0.5);
    specular.endPoint = CGPointMake(1, 0.5);
    specular.zPosition = 1;
    [bar.layer addSublayer:specular];
    bar.specularLayer = specular;

    bar.rimLayer = [CAShapeLayer layer];
    bar.rimLayer.fillColor = nil;
    bar.rimLayer.strokeColor = PBColor(style->border).CGColor;
    bar.rimLayer.zPosition = 2;
    [bar.layer addSublayer:bar.rimLayer];
    [bar addGlow:style->glow count:MIN(style->glow_count, sizeof style->glow / sizeof *style->glow)];

    NSColor *foreground = PBColor(style->foreground);
    NSColor *hoverFill = PBColor(style->highlight);
    NSColor *hoverText = PBColor(style->highlight_text);
    CGFloat requestedSize = isfinite(style->font_size) && style->font_size > 0
        ? style->font_size : NSFont.smallSystemFontSize;
    CGFloat fontSize = MAX(1, MIN(requestedSize, size.height * 0.65));
    NSFont *font = [NSFont systemFontOfSize:fontSize weight:NSFontWeightMedium];
    bar.down = style->popup_under != 0;
    bar.rowHeight = size.height;
    if (style->passive == 2) {
        CGFloat side = round(size.height * 0.46);
        bar.tick = PBCheck(CGRectMake((size.width - side) / 2, (size.height - side) / 2, side, side), NO,
                           foreground, MAX(panel.backingScaleFactor, 1), 0.10);
        bar.tick.zPosition = 3;
        bar.tickHome = size.width / 2;
        [bar.layer addSublayer:bar.tick];
        [bar setAccessibilityElement:YES];
        [bar setAccessibilityRole:NSAccessibilityStaticTextRole];
        [bar setAccessibilityLabel:PBString(items[0].title)];
        return bar;
    }
    if (style->passive) {
        BOOL done = [PBString(items[0].symbol) isEqualToString:@"checkmark"] && size.width > 60;
        CGFloat inset = done ? 26 : 8;
        NSTextField *notice = PBLabel(PBString(items[0].title), font, inset,
                                      MAX(0, size.width - inset - (done ? 12 : 8)), size.height / 2);
        notice.textColor = foreground;
        if (done) {
            CGFloat side = 13;
            CAShapeLayer *tick = PBCheck(CGRectMake(11, (size.height - side) / 2, side, side), NO, foreground,
                                         MAX(panel.backingScaleFactor, 1), 0.06);
            tick.zPosition = 3;
            [bar.layer addSublayer:tick];
        }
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

    // The row keeps to the edge next to the text while the outer part grows.
    NSAutoresizingMaskOptions stay = bar.down ? NSViewMinYMargin : NSViewMaxYMargin;
    BOOL swells = style->magnify != 0;
    bar.swell = swells ? 1.16 : 1.05;
    BOOL lens = swells && !style->show_labels && !style->second_row && !PBReduceMotion();
    BOOL detailed = NO;
    NSMutableArray<PBLensIcon *> *icons = [NSMutableArray arrayWithCapacity:count];

    CGFloat left = 0;
    for (size_t i = 0; i < count; ++i) {
        CGFloat width = items[i].width;
        if (width == 0) continue;
        if (items[i].enabled == 2) {
            BOOL done = [PBString(items[i].symbol) isEqualToString:@"checkmark"];
            CGFloat inset = done ? 27 : 6;
            NSTextField *words = PBLabel(PBString(items[i].title), font, left + inset,
                                         MAX(0, width - inset - (done ? 4 : 6)), size.height / 2);
            words.textColor = done ? foreground : [foreground colorWithAlphaComponent:0.62 * foreground.alphaComponent];
            words.autoresizingMask = stay;
            [words setAccessibilityElement:YES];
            [bar addSubview:words];
            if (done) {
                CAShapeLayer *tick = PBCheck(CGRectMake(left + 11, (size.height - 13) / 2, 13, 13), NO, foreground,
                                             MAX(panel.backingScaleFactor, 1), 0.06);
                tick.zPosition = 3;
                [bar.layer addSublayer:tick];
            }
            left += width;
            continue;
        }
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
        button.autoresizingMask = stay;
        button.detail = PBString(items[i].detail);
        detailed |= button.detail.length > 0;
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
        PBLensIcon *icon = [[PBLensIcon alloc] init];
        icon.slot = button.frame;
        icon.rest = NSMakeRect(left + x, centerY - side / 2, side, side);
        icon.symbol = PBString(items[i].symbol);
        icon.title = title;
        [icons addObject:icon];
        lens &= side > 0 && button.enabled;
        left += width;
    }
    if (lens && icons.count) {
        bar.lens = [[PBLens alloc] initWithIcons:icons style:style barSize:size];
        __weak PBPopupView *weak = bar;
        bar.lens.onActive = ^(BOOL active) {
            for (PBPopupButton *button in weak.actionButtons) button.glyphView.hidden = active;
            if (!active) [((PBPopupPanel *)weak.window).catcher orderOut:nil];
        };
        for (PBPopupButton *button in bar.actionButtons) button.toolTip = nil;
    }
    if (detailed) {
        NSTextField *detail = [NSTextField wrappingLabelWithString:@""];
        detail.font = [NSFont systemFontOfSize:fontSize weight:NSFontWeightRegular];
        detail.textColor = foreground;
        detail.selectable = NO;
        detail.maximumNumberOfLines = 3;
        detail.cell.truncatesLastVisibleLine = YES;
        detail.wantsLayer = YES;
        detail.autoresizingMask = stay;
        [bar addSubview:detail];
        bar.detailView = detail;
        bar.detailLine = [CALayer layer];
        bar.detailLine.backgroundColor = [foreground colorWithAlphaComponent:0.14].CGColor;
        bar.detailLine.opacity = 0;
        [bar.layer addSublayer:bar.detailLine];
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
    panel.click = panel.settled = -1;
    [panel clearMotion];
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
        panel.click = panel.settled = -1;
        panel.catcher = [[PBCatcher alloc] init];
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
        [panel.catcher close];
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
        panel.click = panel.settled = -1;
        [panel clearMotion];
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
        // A visible bar that is only refreshed stays put; one summoned somewhere else enters.
        // Other commands in the same place, such as a second row, flow in one by one. That row
        // is narrower and sits under the pointer, somewhere along the old one.
        NSMutableString *signature = [NSMutableString string];
        for (size_t i = 0; i < count; ++i) [signature appendFormat:@"%@\n", PBString(items[i].title)];
        BOOL changed = panel.signature && ![panel.signature isEqualToString:signature];
        BOOL within = changed && fabs(NSMinY(frame) - NSMinY(panel.frame)) <= 24 &&
            NSMidX(frame) >= NSMinX(panel.frame) && NSMidX(frame) <= NSMaxX(panel.frame);
        BOOL moved = !within &&
            hypot(NSMidX(frame) - NSMidX(panel.frame), NSMinY(frame) - NSMinY(panel.frame)) > 24;
        BOOL entering = !panel.visible || panel.alphaValue < 0.99 || moved;
        BOOL passive = style->passive != 0;
        BOOL swapping = !entering && changed;
        // A finished command folds the bar into a tick.
        BOOL folding = style->passive == 2 && panel.visible && panel.alphaValue > 0.99 && !PBReduceMotion();
        if (folding) entering = swapping = NO;
        NSRect oldFrame = panel.frame;
        CGFloat oldWidth = NSWidth(oldFrame);
        panel.signature = signature;
        NSUInteger generation = ++panel.generation;
        PBResetPanelAlpha(panel);
        [panel clearMotion];
        PBPopupView *bar = PBMakeBar(panel, frame.size, style, items, count);
        if (panel.generation != generation) return;
        panel.click = panel.settled = -1;
        panel.ignoresMouseEvents = YES;
        [panel setFrame:frame display:NO];
        if (panel.generation != generation) return;
        panel.contentView = bar;
        if (panel.generation != generation) return;
        [bar updateRim];
        if (!passive) {
            [CATransaction begin];
            [panel displayIfNeeded];
            if (panel.generation != generation) { [CATransaction commit]; return; }
            NSPoint pointer = panel.mouseLocationOutsideOfEventStream;
            for (PBPopupButton *button in bar.actionButtons) [button prepareAtWindowPoint:pointer];
            [CATransaction commit];
        }
        if (panel.generation != generation) return;
        panel.ignoresMouseEvents = passive;
        [panel orderFrontRegardless];
        if (panel.generation != generation) return;
        [panel displayIfNeeded];
        if (panel.generation != generation) return;
        if (folding) {
            [panel setFrame:oldFrame display:NO];
            if (panel.generation != generation) return;
            [panel glideTo:frame seconds:0.20];
        } else if (entering && !PBReduceMotion() && bar.layer) {
            [CATransaction begin];
            [CATransaction setDisableActions:YES];
            CALayer *layer = bar.layer;
            NSValue *rest = [NSValue valueWithCATransform3D:CATransform3DIdentity];
            [layer setValue:rest forKey:@"transform"];
            layer.opacity = 1.0;
            CASpringAnimation *scale = [CASpringAnimation animationWithKeyPath:@"transform"];
            // A second row comes out of the bar it belongs to.
            CGFloat rise = style->second_row ? (bar.down ? 9 : -9) : 0;
            CATransform3D small = PBCenteredScaleTransform(layer, 0, style->second_row ? 0.90 : 0.95);
            small.m42 += rise;
            scale.fromValue = [NSValue valueWithCATransform3D:small];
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
            [bar runGlow];
            // The icons rise into place just behind the glass.
            CFTimeInterval delay = 0.02;
            for (PBPopupButton *button in bar.actionButtons) {
                PBArrive(button.glyphView.layer, 0, button.isFlipped ? 5 : -5, delay);
                if (style->second_row) PBArrive(button.labelView.layer, 0, bar.down ? 4 : -4, delay);
                delay += 0.014;
            }
            [CATransaction commit];
        } else if (swapping && !PBReduceMotion() && bar.layer) {
            [CATransaction begin];
            [CATransaction setDisableActions:YES];
            CALayer *layer = bar.layer;
            // The glass leans from its old width into the new one.
            CGFloat stretch = MAX(0.92, MIN(1.05, oldWidth / MAX(1, NSWidth(frame))));
            CASpringAnimation *settle = [CASpringAnimation animationWithKeyPath:@"transform"];
            settle.fromValue = [NSValue valueWithCATransform3D:
                PBAboutCenter(layer, CATransform3DMakeScale(stretch, 0.97, 1))];
            settle.toValue = [NSValue valueWithCATransform3D:CATransform3DIdentity];
            settle.stiffness = 460.0;
            settle.damping = 28.0;
            settle.duration = settle.settlingDuration;
            [layer addAnimation:settle forKey:@"popbar.panelSwap"];
            CFTimeInterval delay = 0;
            for (PBPopupButton *button in bar.actionButtons) {
                PBArrive(button.glyphView.layer, 9, 0, delay);
                PBArrive(button.labelView.layer, 9, 0, delay);
                delay += 0.018;
            }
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

int32_t pb_panel_take_settled(void *handle) {
    if (!handle) return -1;
    PBPopupPanel *panel = (__bridge PBPopupPanel *)handle;
    int32_t settled = panel.settled;
    panel.settled = -1;
    return settled;
}

void pb_panel_hold(void *handle, int32_t index) {
    if (!handle) return;
    @autoreleasepool {
        PBPopupPanel *panel = (__bridge PBPopupPanel *)handle;
        PBPopupView *bar = (PBPopupView *)panel.contentView;
        if (!panel.visible || ![bar isKindOfClass:PBPopupView.class]) return;
        PBPopupButton *held = nil;
        for (PBPopupButton *button in bar.actionButtons) if (button.tag == index) held = button;
        if (bar.heldButton == held) return;
        PBPopupButton *before = bar.heldButton, *hovered = bar.hoveredButton;
        bar.heldButton = held;
        // Letting go puts out an item that only its second row kept lit.
        BOOL under = NO;
        if (hovered && NSPointInRect(panel.mouseLocationOutsideOfEventStream, hovered.frame)) under = YES;
        PBPopupButton *lit = hovered && (hovered != before || under) ? hovered : nil;
        [bar updateHoverForButton:lit hovered:lit != nil pressed:NO animated:YES];
    }
}

uint32_t pb_panel_frame(void *handle, double *frame) {
    if (!handle || !frame) return 0;
    PBPopupPanel *panel = (__bridge PBPopupPanel *)handle;
    NSScreen *primary = NSScreen.screens.firstObject;
    if (!panel.visible || !primary) return 0;
    NSRect at = panel.restingFrame;
    frame[0] = NSMinX(at) - NSMinX(primary.frame);
    frame[1] = NSMaxY(primary.frame) - NSMaxY(at);
    frame[2] = NSWidth(at);
    frame[3] = NSHeight(at);
    return 1;
}
