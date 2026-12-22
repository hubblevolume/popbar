#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#include "glass.h"
#include "result_panel.h"

static const CGFloat PBPad = 16, PBHeader = 60, PBFooter = 54, PBButtonHeight = 28;
static const CGFloat PBMinHeight = 156, PBCorner = 16, PBTile = 30;

static CAMediaTimingFunction *PBEase(NSString *name) { return [CAMediaTimingFunction functionWithName:name]; }

// Run a spring from the pose on screen now, so an interrupted move never jumps.
static void PBSpring(CALayer *layer, NSString *key, CATransform3D to, CGFloat stiffness, CGFloat damping) {
    CATransform3D from = [layer animationForKey:key] && layer.presentationLayer
        ? layer.presentationLayer.transform : layer.transform;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    layer.transform = to;
    [CATransaction commit];
    [layer removeAnimationForKey:key];
    if (PBReduceMotion()) return;
    CASpringAnimation *spring = [CASpringAnimation animationWithKeyPath:@"transform"];
    spring.fromValue = [NSValue valueWithCATransform3D:from];
    spring.toValue = [NSValue valueWithCATransform3D:to];
    spring.stiffness = stiffness;
    spring.damping = damping;
    spring.duration = spring.settlingDuration;
    [layer addAnimation:spring forKey:key];
}

static void PBFade(CALayer *layer, float to, CFTimeInterval duration) {
    if (layer.opacity == to) return;
    float from = layer.presentationLayer ? layer.presentationLayer.opacity : layer.opacity;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    layer.opacity = to;
    [CATransaction commit];
    if (PBReduceMotion()) return;
    CABasicAnimation *fade = [CABasicAnimation animationWithKeyPath:@"opacity"];
    fade.fromValue = @(from);
    fade.toValue = @(to);
    fade.duration = duration;
    fade.timingFunction = PBEase(kCAMediaTimingFunctionEaseOut);
    [layer addAnimation:fade forKey:@"popbar.fade"];
}

static void PBRepeat(CALayer *layer, NSString *path, id from, id to, CFTimeInterval duration, BOOL back) {
    if (PBReduceMotion() || [layer animationForKey:path]) return;
    CABasicAnimation *loop = [CABasicAnimation animationWithKeyPath:path];
    loop.fromValue = from;
    loop.toValue = to;
    loop.duration = duration;
    loop.autoreverses = back;
    loop.repeatCount = HUGE_VALF;
    loop.timingFunction = PBEase(back ? kCAMediaTimingFunctionEaseInEaseOut : kCAMediaTimingFunctionLinear);
    [layer addAnimation:loop forKey:path];
}

// ---------------------------------------------------------------------------
// Pieces
// ---------------------------------------------------------------------------

@interface PBResultPill : NSButton
@property(nonatomic) NSImageView *glyph;
@property(nonatomic) NSTextField *label;
@property(nonatomic) CAShapeLayer *check;
@property(nonatomic) NSColor *fill;
@property(nonatomic) NSColor *hoverFill;
@property(nonatomic) NSColor *ink;
@property(nonatomic) BOOL hovered;
@property(nonatomic) BOOL down;
@property(nonatomic) BOOL turns; // the close cross turns under the pointer
@property(nonatomic) NSUInteger confirmations;
- (void)repaint;
@end

@implementation PBResultPill
- (instancetype)initWithFrame:(NSRect)frame {
    if ((self = [super initWithFrame:frame])) {
        self.bordered = NO;
        self.title = @"";
        self.wantsLayer = YES;
        self.layer.cornerCurve = kCACornerCurveContinuous;
        [self setButtonType:NSButtonTypeMomentaryChange];
        _glyph = [[NSImageView alloc] initWithFrame:NSZeroRect];
        _glyph.imageScaling = NSImageScaleNone;
        _glyph.wantsLayer = YES;
        [_glyph setAccessibilityElement:NO];
        _label = [NSTextField labelWithString:@""];
        _label.font = [NSFont systemFontOfSize:12.5 weight:NSFontWeightMedium];
        _label.wantsLayer = YES;
        [_label setAccessibilityElement:NO];
        [self addSubview:_glyph];
        [self addSubview:_label];
    }
    return self;
}
- (BOOL)acceptsFirstMouse:(NSEvent *)event { (void)event; return YES; }
- (BOOL)mouseDownCanMoveWindow { return NO; }
- (NSView *)hitTest:(NSPoint)point { return [super hitTest:point] ? self : nil; }

- (CGFloat)wantedWidth {
    CGFloat text = ceil(_label.fittingSize.width);
    return _glyph.image ? text + 15 + 5 + 2 * 11 : text + 2 * 10;
}

- (void)layout {
    [super layout];
    CGFloat w = NSWidth(self.bounds), h = NSHeight(self.bounds), side = 15;
    self.layer.cornerRadius = MIN(9, h / 2);
    if (!_label.stringValue.length) {
        _glyph.frame = NSMakeRect((w - side) / 2, (h - side) / 2, side, side);
        return;
    }
    NSSize text = _label.fittingSize;
    if (!_glyph.image) {
        _label.frame = NSMakeRect(floor((w - text.width) / 2), floor((h - text.height) / 2),
                                  ceil(text.width) + 1, text.height);
        return;
    }
    CGFloat left = floor((w - side - 5 - text.width) / 2);
    _glyph.frame = NSMakeRect(left, (h - side) / 2, side, side);
    _label.frame = NSMakeRect(left + side + 5, floor((h - text.height) / 2), ceil(text.width) + 1, text.height);
}

- (void)repaint {
    BOOL lit = self.enabled && (_hovered || _down);
    CGColorRef to = (lit ? _hoverFill : _fill).CGColor;
    CALayer *layer = self.layer;
    if (!PBReduceMotion() && self.window.visible && layer.backgroundColor &&
        !CGColorEqualToColor(layer.backgroundColor, to)) {
        CABasicAnimation *tint = [CABasicAnimation animationWithKeyPath:@"backgroundColor"];
        tint.fromValue = (id)(layer.presentationLayer ?: layer).backgroundColor;
        tint.toValue = (__bridge id)to;
        tint.duration = 0.16;
        tint.timingFunction = PBEase(kCAMediaTimingFunctionEaseOut);
        [layer addAnimation:tint forKey:@"popbar.tint"];
    }
    layer.backgroundColor = to;
    NSColor *ink = self.enabled ? _ink : [_ink colorWithAlphaComponent:0.34];
    _glyph.contentTintColor = ink;
    _label.textColor = ink;
}

- (void)pose {
    if (PBReduceMotion()) return;
    BOOL lit = self.enabled && _hovered && !_down;
    CATransform3D glyph = CATransform3DIdentity;
    if (lit) glyph = _turns ? CATransform3DMakeRotation(M_PI_2, 0, 0, 1) : CATransform3DMakeScale(1.12, 1.12, 1);
    PBSpring(_glyph.layer, @"popbar.glyph", PBAboutCenter(_glyph.layer, glyph), 420, 20);
    CGFloat scale = _down ? 0.94 : 1;
    // Released, it swings a touch past its size before resting.
    PBSpring(self.layer, @"popbar.press", PBAboutCenter(self.layer, CATransform3DMakeScale(scale, scale, 1)),
             560, _down ? 40 : 19);
}

- (void)highlight:(BOOL)flag {
    [super highlight:flag];
    BOOL down = flag && self.enabled;
    if (down == _down) return;
    _down = down;
    [self repaint];
    [self pose];
}

- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    for (NSTrackingArea *area in self.trackingAreas.copy) [self removeTrackingArea:area];
    [self addTrackingArea:[[NSTrackingArea alloc] initWithRect:NSZeroRect
        options:NSTrackingMouseEnteredAndExited | NSTrackingActiveAlways | NSTrackingInVisibleRect
          owner:self userInfo:nil]];
}
- (void)mouseEntered:(NSEvent *)event { (void)event; _hovered = YES; [self repaint]; [self pose]; }
- (void)mouseExited:(NSEvent *)event { (void)event; _hovered = NO; [self repaint]; [self pose]; }

- (void)confirm {
    NSUInteger turn = ++_confirmations;
    [_check removeFromSuperlayer];
    _glyph.alphaValue = 0;
    _check = PBCheck(NSRectToCGRect(_glyph.frame), self.isFlipped, _ink, MAX(self.window.backingScaleFactor, 1), 0.03);
    [self.layer addSublayer:_check];
    if (!PBReduceMotion()) {
        CASpringAnimation *pop = [CASpringAnimation animationWithKeyPath:@"transform"];
        pop.fromValue = [NSValue valueWithCATransform3D:
            PBAboutCenter(self.layer, CATransform3DMakeScale(1.07, 1.07, 1))];
        pop.toValue = [NSValue valueWithCATransform3D:CATransform3DIdentity];
        pop.stiffness = 480;
        pop.damping = 17;
        pop.duration = pop.settlingDuration;
        [self.layer addAnimation:pop forKey:@"popbar.press"];
    }
    __weak PBResultPill *weak = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 1300 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
        PBResultPill *pill = weak;
        if (!pill || pill.confirmations != turn) return;
        [pill.check removeFromSuperlayer];
        pill.check = nil;
        pill.glyph.alphaValue = 1;
        PBArrive(pill.glyph.layer, 0, 0, 0);
    });
}
@end

// Decoration that never takes a click.
@interface PBResultDecor : NSView
@end
@implementation PBResultDecor
- (NSView *)hitTest:(NSPoint)point { (void)point; return nil; }
@end

@interface PBResultPanel : NSPanel
@property(nonatomic) int32_t click;
@property(nonatomic) void (*wake)(void *);
@property(nonatomic) void *wakeContext;
@property(nonatomic) NSUInteger generation;
@property(nonatomic) uint32_t phase;
@property(nonatomic) BOOL upward;
@property(nonatomic) CGFloat edge;
@property(nonatomic) NSPoint placed;
// Glass
@property(nonatomic) NSVisualEffectView *backdrop;
@property(nonatomic) PBResultDecor *ground;
@property(nonatomic) CAGradientLayer *tint;
@property(nonatomic) CAGradientLayer *bloom;
@property(nonatomic) PBResultDecor *rim;
@property(nonatomic) CAGradientLayer *edgeLight;
@property(nonatomic) CALayer *flow;
@property(nonatomic) CAGradientLayer *flowLight;
@property(nonatomic) CALayer *divider;
// Header
@property(nonatomic) PBResultDecor *tile;
@property(nonatomic) CAGradientLayer *tileFill;
@property(nonatomic) NSImageView *mark;
@property(nonatomic) NSTextField *heading;
@property(nonatomic) NSTextField *destination;
@property(nonatomic) PBResultPill *closer;
// Body
@property(nonatomic) NSScrollView *scroll;
@property(nonatomic) NSTextView *body;
@property(nonatomic) CAGradientLayer *scrollMask;
@property(nonatomic) PBResultDecor *skeleton;
@property(nonatomic) CAGradientLayer *sheen;
@property(nonatomic) NSTextField *note;
@property(nonatomic) NSMutableArray<PBResultPill *> *pills;
@property(nonatomic) PBResultDecor *tabCapsule;
@property(nonatomic) NSMutableArray<PBResultPill *> *tabs;
@property(nonatomic, copy) NSString *tabNames;
@property(nonatomic) NSInteger currentTab;
// Motion
@property(nonatomic) NSTimer *ticker;
@property(nonatomic) CFTimeInterval lastTick;
@property(nonatomic) CGFloat height;
@property(nonatomic) CGFloat speed;
@property(nonatomic) CGFloat wanted;
@property(nonatomic) CGFloat textHeight;
@property(nonatomic) BOOL follow;
@property(nonatomic) CGFloat followed;
@property(nonatomic) NSMutableArray<NSArray *> *fresh; // [range, first seen]
@property(nonatomic) NSColor *ink;
- (void)recordClick:(NSButton *)sender;
@end

@implementation PBResultPanel
// The source app keeps the keyboard and its selection, so the result can replace it.
- (BOOL)canBecomeKeyWindow { return NO; }
- (BOOL)canBecomeMainWindow { return NO; }
- (NSRect)constrainFrameRect:(NSRect)frame toScreen:(NSScreen *)screen { (void)screen; return frame; }
- (void)recordClick:(NSButton *)sender {
    if (!self.visible || self.ignoresMouseEvents) return;
    _click = (int32_t)sender.tag;
    if (_wake) _wake(_wakeContext);
}
@end

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

static void PBScrollMask(PBResultPanel *panel) {
    CGFloat view = NSHeight(panel.scroll.bounds), y = NSMinY(panel.scroll.contentView.bounds);
    if (view <= 0) return;
    CGFloat soft = MIN(0.45, 14 / view);
    BOOL above = y > 1, below = panel.textHeight - y - view > 1;
    id solid = (id)NSColor.blackColor.CGColor, clear = (id)[NSColor.blackColor colorWithAlphaComponent:0.06].CGColor;
    CAGradientLayer *mask = panel.scrollMask;
    mask.frame = panel.scroll.layer.bounds;
    // Start is the top of the text whichever way the layer's axis points.
    BOOL flipped = panel.scroll.layer.contentsAreFlipped;
    mask.startPoint = CGPointMake(0.5, flipped ? 0 : 1);
    mask.endPoint = CGPointMake(0.5, flipped ? 1 : 0);
    mask.colors = @[above ? clear : solid, solid, solid, below ? clear : solid];
    mask.locations = @[@0, @(soft), @(1 - soft), @1];
}

static CGFloat PBHead(PBResultPanel *panel) { return PBHeader + (panel.tabs.count ? 34 : 0); }

static void PBArrange(PBResultPanel *panel) {
    const CGFloat width = PB_RESULT_WIDTH, inner = width - 2 * PBPad;
    CGFloat scale = MAX(panel.backingScaleFactor, 1);
    CGFloat height = round(panel.height * scale) / scale;
    NSRect visible = (panel.screen ?: NSScreen.mainScreen).visibleFrame;
    NSRect frame = panel.frame;
    if (panel.visible && !NSEqualPoints(frame.origin, panel.placed)) {
        // The person moved it: grow downwards from where it is now.
        panel.edge = NSMaxY(frame);
        panel.upward = NO;
    }
    CGFloat y = panel.upward ? panel.edge : panel.edge - height;
    // Growing text never runs off the bottom of the screen.
    if (!panel.upward && NSMinY(visible) > y && panel.edge > NSMinY(visible)) {
        y = MIN(NSMinY(visible), NSMaxY(visible) - height);
    }
    NSRect next = NSMakeRect(NSMinX(frame), y, width, height);
    BOOL resized = !NSEqualSizes(next.size, frame.size);
    if (!NSEqualRects(next, frame)) [panel setFrame:next display:NO];
    panel.placed = panel.frame.origin;

    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    NSRect bounds = NSMakeRect(0, 0, width, height);
    if (!NSEqualRects(panel.backdrop.frame, bounds)) {
        panel.backdrop.frame = bounds;
        panel.ground.frame = bounds;
        panel.rim.frame = bounds;
        panel.tint.frame = bounds;
        panel.bloom.frame = CGRectMake(-90, height - 150, 330, 250);
        CGFloat line = 1.0 / scale;
        for (CALayer *lit in @[panel.edgeLight, panel.flow]) {
            BOOL flowing = lit == panel.flow;
            CGFloat stroke = flowing ? 1.5 : line;
            CAShapeLayer *mask = (CAShapeLayer *)lit.mask;
            CGPathRef path = CGPathCreateWithRoundedRect(CGRectInset(bounds, stroke / 2, stroke / 2),
                PBCorner - stroke / 2, PBCorner - stroke / 2, NULL);
            lit.frame = bounds;
            mask.frame = bounds;
            mask.lineWidth = stroke;
            mask.path = path;
            CGPathRelease(path);
        }
        CGFloat side = hypot(width, height) + 20;
        panel.flowLight.bounds = CGRectMake(0, 0, side, side);
        panel.flowLight.position = CGPointMake(width / 2, height / 2);
    }
    panel.divider.frame = CGRectMake(PBPad, PBFooter - 1, inner, 1.0 / scale);
    panel.tile.frame = NSMakeRect(PBPad - 2, height - 14 - PBTile, PBTile, PBTile);
    panel.tileFill.frame = panel.tile.bounds;
    panel.mark.frame = NSInsetRect(panel.tile.bounds, 6, 6);
    panel.closer.frame = NSMakeRect(width - 12 - 26, height - 12 - 26, 26, 26);
    CGFloat left = PBPad - 2 + PBTile + 8, headline = width - left - 46;
    panel.heading.frame = NSMakeRect(left, height - 30, headline, 17);
    panel.destination.frame = NSMakeRect(left, height - 46, headline, 15);
    // A connected mouse would bring back the wide scroller and cut into the text.
    if (panel.scroll.scrollerStyle != NSScrollerStyleOverlay) panel.scroll.scrollerStyle = NSScrollerStyleOverlay;
    NSRect text = NSMakeRect(PBPad, PBFooter + 6, inner, MAX(0, height - PBHead(panel) - PBFooter - 6));
    if (!NSEqualRects(panel.scroll.frame, text)) panel.scroll.frame = text;
    panel.skeleton.frame = NSMakeRect(PBPad, height - PBHead(panel) - 42, inner, 42);

    CGFloat at = PBPad - 2, row = height - PBHeader - 24;
    for (PBResultPill *tab in panel.tabs) {
        NSRect place = NSMakeRect(at, row, tab.wantedWidth, 24);
        if (!NSEqualRects(tab.frame, place)) tab.frame = place;
        at += NSWidth(place) + 2;
        if (tab.tag == panel.currentTab && !NSEqualRects(panel.tabCapsule.frame, place)) {
            NSRect before = panel.tabCapsule.frame;
            panel.tabCapsule.frame = place;
            // The capsule glides along the row to the command just chosen.
            if (!PBReduceMotion() && panel.visible && NSWidth(before) > 0 && NSMinX(before) != NSMinX(place)) {
                CASpringAnimation *glide = [CASpringAnimation animationWithKeyPath:@"transform.translation.x"];
                glide.fromValue = @(NSMinX(before) - NSMinX(place));
                glide.toValue = @0;
                glide.additive = YES;
                glide.stiffness = 420;
                glide.damping = 30;
                glide.duration = glide.settlingDuration;
                [panel.tabCapsule.layer addAnimation:glide forKey:@"popbar.glide"];
            }
        }
    }

    CGFloat right = width - 14;
    for (PBResultPill *pill in panel.pills.reverseObjectEnumerator) {
        CGFloat w = pill.wantedWidth;
        right -= w;
        NSRect place = NSMakeRect(right, 13, w, PBButtonHeight);
        // A scaled layer keeps its pose; only a real change of place needs a new frame.
        if (!NSEqualRects(pill.frame, place)) pill.frame = place;
        right -= 7;
    }
    panel.note.frame = NSMakeRect(PBPad - 2, 13 + (PBButtonHeight - 15) / 2, MAX(0, right - PBPad), 15);
    PBScrollMask(panel);
    [CATransaction commit];
    if (resized) [panel invalidateShadow];
}

static void PBMeasure(PBResultPanel *panel) {
    CGFloat inner = PB_RESULT_WIDTH - 2 * PBPad;
    [panel.body setFrameSize:NSMakeSize(inner, MAX(20, NSHeight(panel.body.frame)))];
    [panel.body.layoutManager ensureLayoutForTextContainer:panel.body.textContainer];
    NSRect used = [panel.body.layoutManager usedRectForTextContainer:panel.body.textContainer];
    panel.textHeight = ceil(NSMaxY(used));
    // Sized here rather than whenever AppKit gets to it: following needs the real end.
    [panel.body setFrameSize:NSMakeSize(inner, MAX(20, panel.textHeight))];
    CGFloat body = panel.phase == PBResultWaiting ? 42 : panel.textHeight;
    panel.wanted = MIN(PB_RESULT_MAX_HEIGHT, MAX(PBMinHeight, PBHead(panel) + body + 6 + PBFooter));
}

// ---------------------------------------------------------------------------
// Motion that follows the text: height, scrolling and words fading in
// ---------------------------------------------------------------------------

static const CFTimeInterval PBInkTime = 0.34;

static BOOL PBInkStep(PBResultPanel *panel, CFTimeInterval now) {
    NSLayoutManager *layout = panel.body.layoutManager;
    NSUInteger length = panel.body.textStorage.length;
    while (panel.fresh.count) {
        // Oldest first, so the finished ones are always at the front.
        CFTimeInterval age = now - [panel.fresh.firstObject[1] doubleValue];
        if (age < PBInkTime) break;
        NSRange range = [panel.fresh.firstObject[0] rangeValue];
        if (NSMaxRange(range) <= length) {
            [layout removeTemporaryAttribute:NSForegroundColorAttributeName forCharacterRange:range];
        }
        [panel.fresh removeObjectAtIndex:0];
    }
    for (NSArray *piece in panel.fresh) {
        NSRange range = [piece[0] rangeValue];
        if (NSMaxRange(range) > length) continue;
        CGFloat t = MAX(0, MIN(1, (now - [piece[1] doubleValue]) / PBInkTime));
        CGFloat shown = t * (2 - t);
        [layout addTemporaryAttribute:NSForegroundColorAttributeName
                                value:[panel.ink colorWithAlphaComponent:panel.ink.alphaComponent * shown]
                    forCharacterRange:range];
    }
    return panel.fresh.count > 0;
}

static void PBScrollTo(PBResultPanel *panel, CGFloat y) {
    [panel.scroll.contentView scrollToPoint:NSMakePoint(0, y)];
    [panel.scroll reflectScrolledClipView:panel.scroll.contentView];
}

static BOOL PBFollowStep(PBResultPanel *panel, CGFloat dt) {
    CGFloat y = NSMinY(panel.scroll.contentView.bounds);
    CGFloat end = MAX(0, panel.textHeight - NSHeight(panel.scroll.contentView.bounds));
    // Scrolling back to read stops the following; returning to the end resumes it.
    // The end itself comes closer while the panel is still growing; that is not a scroll.
    if (y < MIN(panel.followed, end) - 2) panel.follow = NO;
    else if (!panel.follow && end - y < 4) panel.follow = YES;
    if (!panel.follow || panel.phase != PBResultWriting || end - y < 0.5) {
        panel.followed = y;
        return NO;
    }
    CGFloat next = dt > 0 ? y + (end - y) * MIN(1, dt * 12) : end;
    PBScrollTo(panel, next);
    panel.followed = NSMinY(panel.scroll.contentView.bounds);
    return YES;
}

static void PBStop(PBResultPanel *panel) {
    [panel.ticker invalidate];
    panel.ticker = nil;
}

static void PBTick(PBResultPanel *panel) {
    CFTimeInterval now = CACurrentMediaTime();
    CGFloat dt = MIN(1.0 / 30, MAX(0, now - panel.lastTick));
    panel.lastTick = now;
    CGFloat gap = panel.wanted - panel.height;
    BOOL moving = fabs(gap) > 0.25 || fabs(panel.speed) > 2;
    if (moving) {
        // Critically damped: the panel follows its text closely and never overshoots.
        panel.speed += (gap * 420 - panel.speed * 2 * sqrt(420)) * dt;
        panel.height += panel.speed * dt;
        panel.height = MAX(PBMinHeight, MIN(PB_RESULT_MAX_HEIGHT, panel.height));
    } else {
        panel.height = panel.wanted;
        panel.speed = 0;
    }
    PBArrange(panel);
    BOOL scrolling = PBFollowStep(panel, dt);
    if (scrolling) {
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        PBScrollMask(panel);
        [CATransaction commit];
    }
    BOOL inking = PBInkStep(panel, now);
    if (!moving && !inking && !scrolling) PBStop(panel);
}

static void PBRun(PBResultPanel *panel) {
    if (!panel.visible || PBReduceMotion()) {
        PBStop(panel);
        panel.height = panel.wanted;
        panel.speed = 0;
        PBArrange(panel);
        PBFollowStep(panel, 0);
        PBScrollMask(panel);
        return;
    }
    if (panel.ticker) return;
    panel.lastTick = CACurrentMediaTime();
    __weak PBResultPanel *weak = panel;
    panel.ticker = [NSTimer timerWithTimeInterval:1.0 / 60 repeats:YES block:^(NSTimer *timer) {
        PBResultPanel *strong = weak;
        if (strong) PBTick(strong);
        else [timer invalidate];
    }];
    panel.ticker.tolerance = 0.002;
    [NSRunLoop.mainRunLoop addTimer:panel.ticker forMode:NSRunLoopCommonModes];
}

// ---------------------------------------------------------------------------
// Construction
// ---------------------------------------------------------------------------

static NSTextField *PBResultLabel(CGFloat size, NSFontWeight weight) {
    NSTextField *label = [NSTextField labelWithString:@""];
    label.font = [NSFont systemFontOfSize:size weight:weight];
    label.lineBreakMode = NSLineBreakByTruncatingTail;
    label.cell.usesSingleLineMode = YES;
    label.wantsLayer = YES;
    return label;
}

static BOOL PBSetText(NSTextField *label, NSString *text) {
    if ([label.stringValue isEqualToString:text]) return NO;
    label.stringValue = text;
    return YES;
}

static CAShapeLayer *PBStrokeMask(void) {
    CAShapeLayer *mask = [CAShapeLayer layer];
    mask.fillColor = nil;
    mask.strokeColor = NSColor.blackColor.CGColor;
    return mask;
}

static void PBBuildGlass(PBResultPanel *panel, NSRect bounds) {
    panel.backdrop = [[NSVisualEffectView alloc] initWithFrame:NSZeroRect];
    panel.backdrop.state = NSVisualEffectStateActive;
    panel.backdrop.blendingMode = NSVisualEffectBlendingModeBehindWindow;

    panel.ground = [[PBResultDecor alloc] initWithFrame:bounds];
    panel.ground.wantsLayer = YES;
    panel.tint = [CAGradientLayer layer];
    panel.tint.startPoint = CGPointMake(0.5, 0);
    panel.tint.endPoint = CGPointMake(0.5, 1);
    [panel.ground.layer addSublayer:panel.tint];
    // A soft pool of the accent behind the title.
    panel.bloom = [CAGradientLayer layer];
    panel.bloom.type = kCAGradientLayerRadial;
    panel.bloom.startPoint = CGPointMake(0.5, 0.5);
    panel.bloom.endPoint = CGPointMake(1, 1);
    [panel.ground.layer addSublayer:panel.bloom];
    panel.divider = [CALayer layer];
    [panel.ground.layer addSublayer:panel.divider];

    panel.rim = [[PBResultDecor alloc] initWithFrame:bounds];
    panel.rim.wantsLayer = YES;
    panel.edgeLight = [CAGradientLayer layer];
    panel.edgeLight.startPoint = CGPointMake(0.5, 0);
    panel.edgeLight.endPoint = CGPointMake(0.5, 1);
    panel.edgeLight.mask = PBStrokeMask();
    [panel.rim.layer addSublayer:panel.edgeLight];
    // Light that runs round the edge while the answer is being written.
    panel.flow = [CALayer layer];
    panel.flow.mask = PBStrokeMask();
    panel.flow.opacity = 0;
    panel.flowLight = [CAGradientLayer layer];
    panel.flowLight.type = kCAGradientLayerConic;
    panel.flowLight.startPoint = CGPointMake(0.5, 0.5);
    panel.flowLight.endPoint = CGPointMake(0.5, 0);
    [panel.flow addSublayer:panel.flowLight];
    [panel.rim.layer addSublayer:panel.flow];
}

static void PBBuildSkeleton(PBResultPanel *panel) {
    CGFloat inner = PB_RESULT_WIDTH - 2 * PBPad;
    panel.skeleton = [[PBResultDecor alloc] initWithFrame:NSMakeRect(0, 0, inner, 42)];
    panel.skeleton.wantsLayer = YES;
    panel.skeleton.layer.opacity = 0;
    CAShapeLayer *bars = [CAShapeLayer layer];
    CGMutablePathRef path = CGPathCreateMutable();
    const CGFloat widths[] = {1.0, 0.88, 0.56};
    for (int i = 0; i < 3; ++i) {
        CGPathAddRoundedRect(path, NULL, CGRectMake(0, 32 - i * 16, inner * widths[i], 8), 4, 4);
    }
    bars.path = path;
    CGPathRelease(path);
    panel.skeleton.layer.mask = bars;
    panel.sheen = [CAGradientLayer layer];
    panel.sheen.startPoint = CGPointMake(0, 0.5);
    panel.sheen.endPoint = CGPointMake(1, 0.5);
    panel.sheen.frame = CGRectMake(-inner * 0.6, 0, inner * 0.6, 42);
    [panel.skeleton.layer addSublayer:panel.sheen];
}

static void PBBuildBody(PBResultPanel *panel) {
    CGFloat inner = PB_RESULT_WIDTH - 2 * PBPad;
    panel.scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 0, inner, 40)];
    panel.scroll.wantsLayer = YES;
    panel.scroll.drawsBackground = NO;
    panel.scroll.hasVerticalScroller = YES;
    panel.scroll.autohidesScrollers = YES;
    panel.scroll.scrollerStyle = NSScrollerStyleOverlay;
    panel.scroll.verticalScrollElasticity = NSScrollElasticityAllowed;
    panel.scrollMask = [CAGradientLayer layer];
    panel.scroll.layer.mask = panel.scrollMask;
    panel.body = [[NSTextView alloc] initWithFrame:NSMakeRect(0, 0, inner, 20)];
    panel.body.drawsBackground = NO;
    panel.body.editable = NO;
    panel.body.selectable = NO;
    panel.body.verticallyResizable = YES;
    panel.body.horizontallyResizable = NO;
    panel.body.autoresizingMask = NSViewWidthSizable;
    panel.body.textContainerInset = NSZeroSize;
    panel.body.textContainer.lineFragmentPadding = 0;
    panel.body.textContainer.widthTracksTextView = YES;
    panel.body.textContainer.containerSize = NSMakeSize(inner, CGFLOAT_MAX);
    panel.body.minSize = NSZeroSize;
    panel.body.maxSize = NSMakeSize(inner, CGFLOAT_MAX);
    panel.scroll.documentView = panel.body;
    panel.scroll.contentView.postsBoundsChangedNotifications = YES;
    __weak PBResultPanel *weak = panel;
    [NSNotificationCenter.defaultCenter addObserverForName:NSViewBoundsDidChangeNotification
        object:panel.scroll.contentView queue:nil usingBlock:^(NSNotification *note) {
            (void)note;
            PBResultPanel *strong = weak;
            if (!strong) return;
            [CATransaction begin];
            [CATransaction setDisableActions:YES];
            PBScrollMask(strong);
            [CATransaction commit];
        }];
}

void *pb_result_create(void (*wake)(void *), void *context) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        PBResultPanel *panel = [[PBResultPanel alloc]
            initWithContentRect:NSMakeRect(0, 0, PB_RESULT_WIDTH, PBMinHeight)
                      styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
                        backing:NSBackingStoreBuffered defer:YES];
        panel.click = -1;
        panel.wake = wake;
        panel.wakeContext = context;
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
        panel.movableByWindowBackground = YES;
        [panel setAccessibilityLabel:@"PopBar AI 结果"];
        panel.height = panel.wanted = PBMinHeight;
        panel.fresh = [NSMutableArray array];
        panel.pills = [NSMutableArray array];
        panel.tabs = [NSMutableArray array];
        panel.currentTab = -1;

        NSView *root = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, PB_RESULT_WIDTH, PBMinHeight)];
        root.wantsLayer = YES;
        root.layer.cornerRadius = PBCorner;
        root.layer.cornerCurve = kCACornerCurveContinuous;
        root.layer.masksToBounds = YES;
        panel.contentView = root;
        PBBuildGlass(panel, root.bounds);
        PBBuildBody(panel);
        PBBuildSkeleton(panel);

        panel.tile = [[PBResultDecor alloc] initWithFrame:NSMakeRect(0, 0, PBTile, PBTile)];
        panel.tile.wantsLayer = YES;
        panel.tileFill = [CAGradientLayer layer];
        panel.tileFill.startPoint = CGPointMake(0, 1);
        panel.tileFill.endPoint = CGPointMake(1, 0);
        panel.tileFill.cornerRadius = 9;
        panel.tileFill.cornerCurve = kCACornerCurveContinuous;
        panel.tileFill.borderWidth = 0.5;
        [panel.tile.layer addSublayer:panel.tileFill];
        panel.mark = [[NSImageView alloc] initWithFrame:NSZeroRect];
        panel.mark.imageScaling = NSImageScaleNone;
        panel.mark.wantsLayer = YES;
        [panel.tile addSubview:panel.mark];
        panel.heading = PBResultLabel(13, NSFontWeightSemibold);
        panel.destination = PBResultLabel(11, NSFontWeightRegular);
        panel.note = PBResultLabel(11, NSFontWeightRegular);

        panel.tabCapsule = [[PBResultDecor alloc] initWithFrame:NSZeroRect];
        panel.tabCapsule.wantsLayer = YES;
        panel.tabCapsule.layer.cornerRadius = 8;
        panel.tabCapsule.layer.cornerCurve = kCACornerCurveContinuous;
        panel.tabCapsule.layer.borderWidth = 0.5;

        panel.closer = [[PBResultPill alloc] initWithFrame:NSZeroRect];
        panel.closer.turns = YES;
        panel.closer.tag = PB_RESULT_CLOSE;
        panel.closer.target = panel;
        panel.closer.action = @selector(recordClick:);
        panel.closer.toolTip = @"关闭";
        [panel.closer setAccessibilityLabel:@"关闭"];
        panel.closer.glyph.image = PBSymbol(@"xmark", 12);

        for (NSView *view in @[panel.backdrop, panel.ground, panel.tile, panel.heading, panel.destination,
                               panel.tabCapsule, panel.scroll, panel.skeleton, panel.note, panel.closer, panel.rim]) {
            [root addSubview:view];
        }
        return (__bridge_retained void *)panel;
    }
}

void pb_result_destroy(void *handle) {
    if (!handle) return;
    @autoreleasepool {
        PBResultPanel *panel = (__bridge_transfer PBResultPanel *)handle;
        ++panel.generation;
        PBStop(panel);
        panel.wake = NULL;
        panel.wakeContext = NULL;
        [panel orderOut:nil];
        [panel close];
    }
}

// ---------------------------------------------------------------------------
// Content
// ---------------------------------------------------------------------------

// The bar's light highlight is a pale wash; a button that acts needs a firmer colour.
static NSColor *PBActFill(const PBResultContent *content) {
    if (content->material_mode != 0) return PBColor(content->accent);
    return [PBColor(content->accent_text) blendedColorWithFraction:0.35 ofColor:PBColor(0x18A673FF)];
}
static NSColor *PBActInk(const PBResultContent *content) {
    return content->material_mode != 0 ? PBColor(content->accent_text) : NSColor.whiteColor;
}

static NSString *PBButtonSymbol(NSString *title) {
    NSDictionary *symbols = @{
        @"替换": @"arrow.left.arrow.right", @"拷贝": @"doc.on.doc", @"重试": @"arrow.clockwise",
        @"停止": @"stop.fill", @"接口设置": @"gearshape", @"取消": @"xmark", @"仍要发送": @"paperplane", @"发送": @"paperplane",
    };
    return symbols[title] ?: @"ellipsis";
}

static void PBResultButtons(PBResultPanel *panel, const PBResultContent *content,
                            const PBResultButton *buttons, size_t count) {
    NSMutableArray<PBResultPill *> *next = [NSMutableArray arrayWithCapacity:count];
    NSColor *ink = PBColor(content->foreground), *accent = PBActFill(content);
    CFTimeInterval delay = panel.visible ? 0 : 0.08;
    for (size_t i = 0; i < count; ++i) {
        // A button that stays keeps its view, so a press or a tick is never cut short.
        PBResultPill *pill = nil;
        for (PBResultPill *old in panel.pills) if (old.tag == buttons[i].command) pill = old;
        BOOL added = pill == nil;
        if (added) {
            pill = [[PBResultPill alloc] initWithFrame:NSZeroRect];
            pill.tag = buttons[i].command;
            pill.target = panel;
            pill.action = @selector(recordClick:);
            NSString *title = PBString(buttons[i].title);
            pill.label.stringValue = title;
            [pill setAccessibilityLabel:title];
            pill.glyph.image = PBSymbol(PBButtonSymbol(title), 15);
            [panel.contentView addSubview:pill positioned:NSWindowBelow relativeTo:panel.rim];
        }
        BOOL enabled = buttons[i].enabled != 0, primary = buttons[i].primary && enabled;
        pill.enabled = enabled;
        pill.ink = primary ? PBActInk(content) : ink;
        pill.fill = primary ? accent : [ink colorWithAlphaComponent:enabled ? 0.085 : 0.045];
        pill.hoverFill = primary ? [accent blendedColorWithFraction:0.16 ofColor:ink]
                                 : [ink colorWithAlphaComponent:0.16];
        [pill repaint];
        [next addObject:pill];
        if (added) {
            PBArrive(pill.layer, 0, -6, delay);
            delay += 0.03;
        }
    }
    for (PBResultPill *old in panel.pills) if (![next containsObject:old]) [old removeFromSuperview];
    panel.pills = next;
}

// The other commands sit under the title. Ones that do not fit stay on the bar's own row.
static void PBResultTabs(PBResultPanel *panel, const PBResultContent *content) {
    NSColor *ink = PBColor(content->foreground);
    NSMutableString *names = [NSMutableString string];
    for (size_t i = 0; i < content->tab_count; ++i) {
        [names appendFormat:@"%d %s\n", content->tabs[i].command, content->tabs[i].title];
        if (content->tabs[i].primary) panel.currentTab = content->tabs[i].command;
    }
    BOOL shown = panel.tabs.count == 0;
    for (PBResultPill *tab in panel.tabs) shown |= tab.tag == panel.currentTab;
    if (!shown || ![names isEqualToString:panel.tabNames ?: @""]) {
        panel.tabNames = names;
        for (PBResultPill *old in panel.tabs) [old removeFromSuperview];
        [panel.tabs removeAllObjects];
        panel.tabCapsule.frame = NSZeroRect;
        CGFloat room = PB_RESULT_WIDTH - 2 * PBPad + 4, currentWidth = 0;
        NSMutableArray<PBResultPill *> *all = [NSMutableArray array];
        for (size_t i = 0; i < content->tab_count; ++i) {
            PBResultPill *tab = [[PBResultPill alloc] initWithFrame:NSZeroRect];
            tab.tag = content->tabs[i].command;
            tab.target = panel;
            tab.action = @selector(recordClick:);
            tab.label.stringValue = PBString(content->tabs[i].title);
            tab.label.font = [NSFont systemFontOfSize:12 weight:NSFontWeightMedium];
            [tab setAccessibilityLabel:tab.label.stringValue];
            if (tab.tag == panel.currentTab) currentWidth = tab.wantedWidth + 2;
            [all addObject:tab];
        }
        CGFloat used = 0;
        CFTimeInterval delay = 0.10;
        for (PBResultPill *tab in all) {
            BOOL current = tab.tag == panel.currentTab;
            CGFloat w = tab.wantedWidth + 2;
            // Always keep room for the command on show.
            if (!current && used + w + currentWidth > room) continue;
            if (current) currentWidth = 0;
            used += w;
            [panel.contentView addSubview:tab positioned:NSWindowBelow relativeTo:panel.rim];
            [panel.tabs addObject:tab];
            PBArrive(tab.layer, 8, 0, delay);
            delay += 0.022;
        }
    }
    panel.tabCapsule.hidden = panel.tabs.count == 0;
    panel.tabCapsule.layer.backgroundColor = [ink colorWithAlphaComponent:0.13].CGColor;
    panel.tabCapsule.layer.borderColor = [ink colorWithAlphaComponent:0.10].CGColor;
    for (PBResultPill *tab in panel.tabs) {
        BOOL current = tab.tag == panel.currentTab;
        for (size_t i = 0; i < content->tab_count; ++i) {
            if (content->tabs[i].command == tab.tag) tab.enabled = content->tabs[i].enabled != 0;
        }
        tab.ink = current ? ink : [ink colorWithAlphaComponent:0.64];
        tab.fill = [ink colorWithAlphaComponent:0];
        tab.hoverFill = [ink colorWithAlphaComponent:current ? 0 : 0.08];
        [tab repaint];
    }
}

static void PBResultBody(PBResultPanel *panel, const PBResultContent *content) {
    NSString *text = PBString(content->text);
    NSColor *ink = [PBColor(content->foreground) colorWithAlphaComponent:content->dim ? 0.68 : 0.96];
    NSTextStorage *storage = panel.body.textStorage;
    BOOL same = [panel.ink isEqual:ink];
    if (same && [text isEqualToString:storage.string]) return;
    panel.ink = ink;
    NSMutableParagraphStyle *paragraph = [NSMutableParagraphStyle new];
    paragraph.lineSpacing = 4;
    paragraph.paragraphSpacing = 2;
    NSDictionary *style = @{
        NSFontAttributeName: [NSFont systemFontOfSize:13.5],
        NSForegroundColorAttributeName: ink,
        NSParagraphStyleAttributeName: paragraph,
    };
    NSUInteger start = 0;
    // A growing answer only gains its new end, so scrolling and layout stay steady.
    if (same && storage.length && [text hasPrefix:storage.string]) {
        start = storage.length;
        [storage appendAttributedString:[[NSAttributedString alloc]
            initWithString:[text substringFromIndex:start] attributes:style]];
    } else {
        [panel.fresh removeAllObjects];
        [storage setAttributedString:[[NSAttributedString alloc] initWithString:text attributes:style]];
        panel.follow = YES;
        panel.followed = 0;
        PBScrollTo(panel, 0);
    }
    if (storage.length > start && !PBReduceMotion()) {
        NSRange range = NSMakeRange(start, storage.length - start);
        [panel.fresh addObject:@[[NSValue valueWithRange:range], @(CACurrentMediaTime())]];
        PBInkStep(panel, CACurrentMediaTime());
    }
}

static void PBResultGlass(PBResultPanel *panel, const PBResultContent *content) {
    BOOL dark = content->material_mode == 1, solid = content->material_mode == 2;
    NSColor *ink = PBColor(content->foreground), *fill = PBColor(content->background);
    NSColor *accent = PBColor(content->accent), *white = NSColor.whiteColor;
    CGFloat r = 0, g = 0, b = 0, a = 0;
    [[fill colorUsingColorSpace:NSColorSpace.sRGBColorSpace] getRed:&r green:&g blue:&b alpha:&a];
    BOOL night = 0.2126 * r + 0.7152 * g + 0.0722 * b < 0.45;
    double opacity = isfinite(content->opacity) ? MAX(0.35, MIN(1.0, content->opacity)) : 0.96;
    panel.appearance = [NSAppearance appearanceNamed:night ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua];
    panel.backdrop.hidden = solid;
    panel.backdrop.material = dark ? NSVisualEffectMaterialHUDWindow : NSVisualEffectMaterialPopover;
    // More tint than the bar: paragraphs need a steadier ground than icons do.
    NSColor *lifted = [fill blendedColorWithFraction:night ? 0.09 : 0.5 ofColor:white];
    CGFloat body = night ? 0.74 : 0.78;
    panel.tint.colors = solid
        ? @[(id)[fill colorWithAlphaComponent:1].CGColor, (id)[fill colorWithAlphaComponent:1].CGColor]
        : @[(id)[fill colorWithAlphaComponent:MIN(1, opacity * (body + 0.08))].CGColor,
            (id)[lifted colorWithAlphaComponent:opacity * (body - 0.10)].CGColor];
    NSColor *mint = night ? [accent blendedColorWithFraction:0.35 ofColor:white]
                          : [accent blendedColorWithFraction:0.45 ofColor:PBColor(content->accent_text)];
    panel.bloom.colors = @[(id)[mint colorWithAlphaComponent:night ? 0.20 : 0.26].CGColor,
                           (id)[mint colorWithAlphaComponent:0].CGColor];
    panel.divider.backgroundColor = [ink colorWithAlphaComponent:0.08].CGColor;
    panel.edgeLight.colors = night
        ? @[(id)[white colorWithAlphaComponent:0.10].CGColor, (id)[white colorWithAlphaComponent:0.16].CGColor,
            (id)[white colorWithAlphaComponent:0.42].CGColor]
        : @[(id)[NSColor colorWithWhite:0 alpha:0.20].CGColor, (id)[NSColor colorWithWhite:0 alpha:0.11].CGColor,
            (id)[NSColor colorWithWhite:0 alpha:0.09].CGColor];
    panel.edgeLight.locations = @[@0, @0.6, @1];
    NSColor *glow = night ? PBColor(0x6BE3B0FF) : PBColor(0x18A673FF);
    NSColor *cool = night ? PBColor(0x6CC8FFFF) : PBColor(0x2B8FE0FF);
    id none = (id)[glow colorWithAlphaComponent:0].CGColor;
    panel.flowLight.colors = @[none, (id)glow.CGColor, (id)cool.CGColor, none, none,
                               (id)[glow colorWithAlphaComponent:0.55].CGColor, none, none];
    panel.flowLight.locations = @[@0, @0.13, @0.21, @0.32, @0.52, @0.64, @0.76, @1];
    panel.skeleton.layer.backgroundColor = [ink colorWithAlphaComponent:0.09].CGColor;
    id faint = (id)[ink colorWithAlphaComponent:0].CGColor;
    panel.sheen.colors = @[faint, (id)[ink colorWithAlphaComponent:0.16].CGColor, faint];

    BOOL problem = content->phase == PBResultProblem;
    NSColor *tile = problem ? PBColor(night ? 0xC9812EFF : 0xE8A24AFF) : PBActFill(content);
    panel.tileFill.colors = @[(id)[tile blendedColorWithFraction:0.22 ofColor:white].CGColor, (id)tile.CGColor];
    panel.tileFill.borderColor = [white colorWithAlphaComponent:night ? 0.22 : 0.5].CGColor;
    panel.mark.contentTintColor = problem ? white : PBActInk(content);
    panel.heading.textColor = ink;
    panel.destination.textColor = [ink colorWithAlphaComponent:0.62];
    panel.note.textColor = [ink colorWithAlphaComponent:0.62];
    panel.closer.ink = [ink colorWithAlphaComponent:0.72];
    panel.closer.fill = [ink colorWithAlphaComponent:0];
    panel.closer.hoverFill = [ink colorWithAlphaComponent:0.13];
    [panel.closer repaint];
}

static void PBResultPhaseChange(PBResultPanel *panel, uint32_t phase, BOOL first) {
    if (!first && phase == panel.phase) return;
    uint32_t before = panel.phase;
    panel.phase = phase;
    BOOL running = phase == PBResultWaiting || phase == PBResultWriting;
    NSString *symbol = phase == PBResultProblem ? @"exclamationmark.triangle" : @"sparkles";
    panel.mark.image = PBSymbol(symbol, 18);
    PBFade(panel.skeleton.layer, phase == PBResultWaiting ? 1 : 0, 0.22);
    PBFade(panel.flow, running ? 1 : 0, running ? 0.35 : 0.6);
    CALayer *mark = panel.mark.layer;
    if (running) {
        CGFloat inner = PB_RESULT_WIDTH - 2 * PBPad;
        PBRepeat(panel.flowLight, @"transform.rotation.z", @0, @(-2 * M_PI), 2.6, NO);
        PBRepeat(panel.bloom, @"opacity", @0.75, @1.0, 1.1, YES);
        PBRepeat(mark, @"opacity", @1.0, @0.55, 0.7, YES);
        if (phase == PBResultWaiting) {
            PBRepeat(panel.sheen, @"position.x", @(-inner * 0.3), @(inner * 1.3), 1.25, NO);
        }
    } else {
        // The glow finishes fading before the light stops moving.
        NSUInteger generation = panel.generation;
        __weak PBResultPanel *weak = panel;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 700 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
            PBResultPanel *strong = weak;
            if (!strong || strong.generation != generation || strong.phase != phase) return;
            [strong.flowLight removeAllAnimations];
        });
        [panel.bloom removeAllAnimations];
        [mark removeAllAnimations];
        if (!first && (before == PBResultWaiting || before == PBResultWriting) && !PBReduceMotion()) {
            CASpringAnimation *pop = [CASpringAnimation animationWithKeyPath:@"transform"];
            CALayer *tile = panel.tile.layer;
            pop.fromValue = [NSValue valueWithCATransform3D:PBAboutCenter(tile, CATransform3DMakeScale(0.82, 0.82, 1))];
            pop.toValue = [NSValue valueWithCATransform3D:CATransform3DIdentity];
            pop.stiffness = 380;
            pop.damping = 14;
            pop.duration = pop.settlingDuration;
            [tile addAnimation:pop forKey:@"popbar.tile"];
        }
    }
    if (phase != PBResultWaiting) [panel.sheen removeAllAnimations];
}

void pb_result_update(void *handle, const PBResultContent *content,
                      const PBResultButton *buttons, size_t count) {
    if (!handle || !content) return;
    @autoreleasepool {
        PBResultPanel *panel = (__bridge PBResultPanel *)handle;
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        PBResultGlass(panel, content);
        PBSetText(panel.heading, PBString(content->title));
        PBSetText(panel.destination, PBString(content->destination));
        if (PBSetText(panel.note, PBString(content->note))) PBArrive(panel.note.layer, 0, -4, 0);
        panel.destination.toolTip = panel.destination.stringValue;
        panel.note.toolTip = panel.note.stringValue;
        PBResultPhaseChange(panel, content->phase, !panel.visible);
        PBResultButtons(panel, content, buttons, count);
        PBResultTabs(panel, content);
        PBResultBody(panel, content);
        PBMeasure(panel);
        // New buttons need their place now; the height may still be on its way.
        PBArrange(panel);
        [CATransaction commit];
        PBRun(panel);
    }
}

void pb_result_confirm(void *handle, int32_t command) {
    if (!handle) return;
    @autoreleasepool {
        PBResultPanel *panel = (__bridge PBResultPanel *)handle;
        for (PBResultPill *pill in panel.pills) if (pill.tag == command) [pill confirm];
    }
}

void pb_result_show(void *handle, double x, double edge, uint32_t upward) {
    if (!handle || !isfinite(x) || !isfinite(edge)) return;
    @autoreleasepool {
        PBResultPanel *panel = (__bridge PBResultPanel *)handle;
        NSScreen *primary = NSScreen.screens.firstObject;
        if (!primary) return;
        ++panel.generation;
        PBStop(panel);
        [panel orderOut:nil];
        panel.click = -1;
        panel.upward = upward != 0;
        panel.edge = NSMaxY(primary.frame) - edge;
        panel.height = panel.wanted;
        panel.speed = 0;
        [panel setFrameOrigin:NSMakePoint(NSMinX(primary.frame) + x,
            panel.upward ? panel.edge : panel.edge - panel.height)];
        PBArrange(panel);
        panel.ignoresMouseEvents = NO;
        [NSAnimationContext beginGrouping];
        NSAnimationContext.currentContext.duration = 0;
        panel.animator.alphaValue = 1;
        [NSAnimationContext endGrouping];
        panel.alphaValue = 1;
        CALayer *layer = panel.contentView.layer;
        [layer removeAllAnimations];
        layer.transform = CATransform3DIdentity;
        [panel orderFrontRegardless];
        PBRun(panel);
        if (PBReduceMotion()) return;
        // It grows out of the side that faces the selection.
        CATransform3D small = PBAboutCenter(layer, CATransform3DMakeScale(0.92, 0.92, 1));
        small.m42 += (panel.upward ? -1 : 1) * 12;
        CASpringAnimation *grow = [CASpringAnimation animationWithKeyPath:@"transform"];
        grow.fromValue = [NSValue valueWithCATransform3D:small];
        grow.toValue = [NSValue valueWithCATransform3D:CATransform3DIdentity];
        grow.stiffness = 380;
        grow.damping = 25;
        grow.duration = grow.settlingDuration;
        [layer addAnimation:grow forKey:@"popbar.resultScale"];
        CABasicAnimation *fade = [CABasicAnimation animationWithKeyPath:@"opacity"];
        fade.fromValue = @0;
        fade.toValue = @1;
        fade.duration = 0.13;
        fade.timingFunction = PBEase(kCAMediaTimingFunctionEaseOut);
        [layer addAnimation:fade forKey:@"popbar.resultFade"];
        PBArrive(panel.tile.layer, 0, -7, 0.04);
        PBArrive(panel.heading.layer, 0, -7, 0.07);
        PBArrive(panel.destination.layer, 0, -7, 0.10);
    }
}

void pb_result_dismiss(void *handle) {
    if (!handle) return;
    @autoreleasepool {
        PBResultPanel *panel = (__bridge PBResultPanel *)handle;
        NSUInteger generation = ++panel.generation;
        panel.click = -1;
        panel.ignoresMouseEvents = YES;
        PBStop(panel);
        void (^done)(void) = ^{
            if (panel.generation != generation) return;
            [panel orderOut:nil];
            panel.alphaValue = 1;
            CALayer *layer = panel.contentView.layer;
            [layer removeAllAnimations];
            // Nothing keeps moving, and no text stays around, in a hidden window.
            for (CALayer *still in @[panel.flowLight, panel.bloom, panel.sheen, panel.mark.layer]) {
                [still removeAllAnimations];
            }
            [panel.fresh removeAllObjects];
            [panel.body.textStorage setAttributedString:[NSAttributedString new]];
            for (PBResultPill *pill in panel.pills) [pill removeFromSuperview];
            [panel.pills removeAllObjects];
            for (PBResultPill *tab in panel.tabs) [tab removeFromSuperview];
            [panel.tabs removeAllObjects];
            panel.tabNames = nil;
            panel.currentTab = -1;
        };
        if (!panel.visible || PBReduceMotion()) {
            done();
            return;
        }
        CALayer *layer = panel.contentView.layer;
        CABasicAnimation *shrink = [CABasicAnimation animationWithKeyPath:@"transform"];
        shrink.fromValue = [NSValue valueWithCATransform3D:(layer.presentationLayer ?: layer).transform];
        CATransform3D small = PBAboutCenter(layer, CATransform3DMakeScale(0.95, 0.95, 1));
        small.m42 += (panel.upward ? -1 : 1) * 6;
        shrink.toValue = [NSValue valueWithCATransform3D:small];
        shrink.duration = 0.15;
        shrink.fillMode = kCAFillModeForwards;
        shrink.removedOnCompletion = NO;
        shrink.timingFunction = PBEase(kCAMediaTimingFunctionEaseIn);
        [layer addAnimation:shrink forKey:@"popbar.resultScale"];
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *context) {
            context.duration = 0.14;
            context.timingFunction = PBEase(kCAMediaTimingFunctionEaseIn);
            panel.animator.alphaValue = 0;
        } completionHandler:done];
        // Behind a locked screen the fade never finishes, and the text must go all the same.
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 300 * NSEC_PER_MSEC), dispatch_get_main_queue(), done);
    }
}

int32_t pb_result_take_click(void *handle) {
    if (!handle) return -1;
    PBResultPanel *panel = (__bridge PBResultPanel *)handle;
    int32_t click = panel.click;
    panel.click = -1;
    return click;
}
