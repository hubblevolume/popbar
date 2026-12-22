// Local AppKit smoke test. Synthetic mouse events are confined to this process;
// no system input is posted, no Accessibility grant is needed, and the
// clipboard is not read or written. Run in a GUI session.
#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <objc/runtime.h>
#include "../src/popup_panel.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <string.h>

static void AssertStationary(CALayer *layer) {
    assert(layer.opacity == 1 && CATransform3DIsIdentity(layer.transform));
    assert(layer.animationKeys.count == 0);
    CALayer *presentation = layer.presentationLayer;
    if (presentation) {
        assert(presentation.opacity == 1 && CATransform3DIsIdentity(presentation.transform));
    }
}

static void AssertRim(NSView *content) {
    CAShapeLayer *rim = nil;
    for (CALayer *layer in content.layer.sublayers) {
        if ([layer isKindOfClass:CAShapeLayer.class]) {
            assert(rim == nil);
            rim = (CAShapeLayer *)layer;
        }
    }
    assert(rim && rim.path && rim.fillColor == nil);
    assert(rim.opacity == 1 && CATransform3DIsIdentity(rim.transform));
    assert(fabs(rim.lineWidth * content.window.backingScaleFactor - 1) < 0.001);
    assert(rim.animationKeys.count == 0);
}

static CALayer *HoverPill(NSView *bar) { return [bar valueForKey:@"hoverPillLayer"]; }
static CALayer *Glyph(NSButton *b) { return ((NSImageView *)[b valueForKey:@"glyphView"]).layer; }
static NSArray<NSButton *> *ActionButtons(NSView *bar) { return [bar valueForKey:@"actionButtons"]; }

static CAAnimation *AnimOfKind(CALayer *layer, NSString *key, NSString *path, Class cls) {
    CAAnimation *a = [layer animationForKey:key];
    if (![a isKindOfClass:cls]) {
        fprintf(stderr, "AnimOfKind mismatch for key=%s layer=%s: got=%s expected=%s keys=%s\n",
                key.UTF8String, layer.name.UTF8String ?: "<unnamed>",
                a ? NSStringFromClass(a.class).UTF8String : "<nil>",
                NSStringFromClass(cls).UTF8String,
                layer.animationKeys.description.UTF8String);
    }
    assert([a isKindOfClass:cls]);
    assert([((CAPropertyAnimation *)a).keyPath isEqualToString:path]);
    assert(!a.autoreverses && a.repeatCount == 0);
    return a;
}

static CABasicAnimation *Anim(CALayer *layer, NSString *key, NSString *path, double duration) {
    CABasicAnimation *a = (id)AnimOfKind(layer, key, path, CABasicAnimation.class);
    assert(fabs(a.duration - duration) < 0.0001);
    return a;
}

static void AssertFixedInk(NSButton *b) {
    AssertStationary(b.layer);
    for (NSView *v in b.subviews) if ([v isKindOfClass:NSTextField.class]) AssertStationary(v.layer);
}

static void Drain(double secs) {
    CFTimeInterval until = CACurrentMediaTime() + secs;
    do {
        [NSApp updateWindows]; [CATransaction flush];
        NSEvent *e = [NSApp nextEventMatchingMask:NSEventMaskAppKitDefined|NSEventMaskApplicationDefined
            untilDate:[NSDate dateWithTimeIntervalSinceNow:.001] inMode:NSDefaultRunLoopMode dequeue:YES];
        if (e) [NSApp sendEvent:e];
    } while (CACurrentMediaTime() < until);
    [CATransaction flush];
}

static void AssertIdleLayers(NSView *bar) {
    for (NSString *key in bar.layer.animationKeys) {
        CAAnimation *a = [bar.layer animationForKey:key];
        assert(a.removedOnCompletion && !a.autoreverses && a.repeatCount == 0);
        assert(a.beginTime > 0 && [bar.layer convertTime:CACurrentMediaTime() fromLayer:nil] >= a.beginTime + a.duration);
    }
    CALayer *pill = HoverPill(bar);
    if (pill) {
        for (NSString *key in pill.animationKeys) {
            CAAnimation *a = [pill animationForKey:key];
            assert(a.removedOnCompletion && !a.autoreverses && a.repeatCount == 0);
            assert(a.beginTime > 0 && [pill convertTime:CACurrentMediaTime() fromLayer:nil] >= a.beginTime + a.duration);
        }
    }
    for (NSButton *b in ActionButtons(bar)) {
        AssertFixedInk(b);
        CALayer *glyph = Glyph(b);
        for (NSString *key in glyph.animationKeys) {
            CAAnimation *a = [glyph animationForKey:key];
            assert(a.removedOnCompletion && !a.autoreverses && a.repeatCount == 0 && a.repeatDuration == 0 && a.speed == 1);
            assert(a.beginTime > 0 && [glyph convertTime:CACurrentMediaTime() fromLayer:nil] >= a.beginTime + a.duration);
        }
        assert(glyph.presentationLayer);
        assert(CATransform3DEqualToTransform(glyph.presentationLayer.transform, glyph.transform));
        assert(fabs(glyph.presentationLayer.opacity - glyph.opacity) < .001);
    }
}

static void AssertPressAndRelease(NSButton *button, BOOL reduceMotion) {
    CALayer *pill = HoverPill(button.superview);
    [button highlight:YES];
    assert(button.highlighted && fabs(pill.opacity - 0.86) < 0.01);
    assert(pill.animationKeys.count == 0);
    [button highlight:NO];
    assert(!button.highlighted);
    if (reduceMotion) {
        assert(pill.animationKeys.count == 0 && Glyph(button).animationKeys.count == 0);
    }
    [button highlight:YES];
    assert(button.highlighted && fabs(pill.opacity - 0.86) < 0.01);
    [button highlight:NO];
    AssertFixedInk(button);
}

static NSEvent *LocalMouse(NSWindow *window, NSEventType type, NSPoint at) {
    return [NSEvent mouseEventWithType:type location:at modifierFlags:0
        timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:window.windowNumber
        context:nil eventNumber:1 clickCount:1 pressure:type == NSEventTypeLeftMouseDown ? 1 : 0];
}

static void ClickLocally(NSApplication *app, NSButton *button, NSPoint at) {
    NSWindow *window = button.window;
    [app postEvent:LocalMouse(window, NSEventTypeLeftMouseUp, at) atStart:YES];
    [button mouseDown:LocalMouse(window, NSEventTypeLeftMouseDown, at)];
}

static NSPoint initialPointer;
static NSPoint TestPointer(id self, SEL cmd) { (void)self; (void)cmd; return initialPointer; }
static void Move(NSButton *b, NSPoint pt) { [b mouseMoved:LocalMouse(b.window, NSEventTypeMouseMoved, pt)]; }

static void AssertMotion(void *panel, NSPanel *w, double x, double y, PBStyle style, BOOL reduced) {
    PBItem items[] = {{"搜索","magnifyingglass",72,1},{"拷贝","doc.on.doc",72,1},{"不可用","scissors",80,0}};
    Class orig = object_getClass(w), proxy = objc_allocateClassPair(orig, "PBMotionPointerWindow", 0);
    SEL s = @selector(mouseLocationOutsideOfEventStream);
    assert(proxy && class_addMethod(proxy, s, (IMP)TestPointer, method_getTypeEncoding(class_getInstanceMethod(orig, s))));
    objc_registerClassPair(proxy); object_setClass(w, proxy); initialPointer = NSMakePoint(-40, -40);
    pb_panel_hide(panel); pb_panel_show(panel, x, y, &style, items, 3);
    NSView *bar = w.contentView;
    NSArray<NSButton *> *buttons = ActionButtons(bar);
    assert(buttons.count == 3);
    NSButton *a = buttons[0], *b = buttons[1], *off = buttons[2];
    CALayer *g = Glyph(a), *pill = HoverPill(bar);
    assert(g && Glyph(b) && Glyph(off) && pill);
    assert([bar valueForKey:@"backdropView"] != nil);

    if (reduced) {
        assert(bar.layer.animationKeys.count == 0 && CATransform3DIsIdentity(bar.layer.transform));
    } else {
        AnimOfKind(bar.layer, @"popbar.panelEnterScale", @"transform", CASpringAnimation.class);
        Anim(bar.layer, @"popbar.panelEnterOpacity", @"opacity", 0.095);
    }

    NSPoint p = NSMakePoint(NSMidX(a.frame), NSMidY(a.frame));
    NSPoint q = NSMakePoint(NSMidX(b.frame), NSMidY(b.frame));
    NSPoint c = NSMakePoint(CGRectGetMidX(g.bounds), CGRectGetMidY(g.bounds));
    NSPoint rest = [g convertPoint:c toLayer:g.superlayer];
    NSRect hit = a.frame, panelFrame = w.frame;

    assert(!NSApp.active);
    Drain(0.90);
    assert(!NSApp.active);
    AssertIdleLayers(bar);

    Move(a, p);
    assert(!NSApp.active);
    assert(pill.opacity == 1.0);
    CGFloat firstPillX = pill.position.x;
    NSPoint hover = [g convertPoint:c toLayer:g.superlayer];
    assert(fabs(rest.x - hover.x) < .001);
    if (reduced) {
        assert(CATransform3DIsIdentity(g.transform) && pill.animationKeys.count == 0 && g.animationKeys.count == 0);
    } else {
        AnimOfKind(g, @"popbar.glyphPose", @"transform", CASpringAnimation.class);
        assert(fabs(g.transform.m11 - 1.05) < .001 && fabs(g.transform.m22 - 1.05) < .001);
        assert(fabs((hover.y - rest.y) - (g.superlayer.contentsAreFlipped ? -1.0 : 1.0)) < .001);
        assert(CATransform3DIsIdentity(Glyph(b).transform)); // only the hovered icon moves
    }
    assert(NSEqualRects(a.frame, hit) && NSEqualRects(w.frame, panelFrame) && [bar hitTest:p] == a);
    AssertFixedInk(a);

    // Slide shared pill from button A to button B.
    Move(b, q);
    Move(a, q);
    assert(pill.opacity == 1.0 && pill.position.x > firstPillX + 10.0);
    if (!reduced) {
        // The spring runs until it settles; a shorter duration would end in a visible snap.
        CASpringAnimation *glide = (id)AnimOfKind(pill, @"popbar.pillPos", @"position", CASpringAnimation.class);
        assert(glide.initialVelocity == 0 && fabs(glide.duration - glide.settlingDuration) < .001);
        // Turning back mid-glide keeps the momentum instead of stopping dead.
        Drain(0.05);
        Move(a, p);
        Move(b, p);
        CASpringAnimation *back = (id)AnimOfKind(pill, @"popbar.pillPos", @"position", CASpringAnimation.class);
        assert(back != glide && back.initialVelocity < 0);
        assert(fabs(back.duration - back.settlingDuration) < .001);
        Move(b, q);
        Move(a, q);
    }
    Move(off, q);
    Move(a, p);
    Move(b, p);
    assert(pill.opacity == 1.0);
    assert(Glyph(off).animationKeys.count == 0 && CATransform3DIsIdentity(Glyph(off).transform));
    Drain(1.00);
    AssertIdleLayers(bar);

    // Leave mid-glide, let the pill fade, come back on the first button: it reappears
    // there, with nothing left of the old journey, and can still travel on.
    CGFloat homeX = pill.position.x;
    Move(b, q);
    Move(a, q);
    CGFloat awayX = pill.position.x;
    NSPoint gone = NSMakePoint(-25, -25);
    Move(a, gone);
    Move(b, gone);
    Drain(0.13);
    Move(a, p);
    assert([pill animationForKey:@"popbar.pillPos"] == nil);
    assert(fabs(pill.position.x - homeX) < .001);
    Move(b, q);
    Move(a, q);
    assert(fabs(pill.position.x - awayX) < .001);
    Move(a, p);
    Move(b, p);
    Drain(1.00);
    AssertIdleLayers(bar);
    AssertPressAndRelease(a, reduced);

    // Mouse-down inside, up outside: must cancel click cleanly.
    NSPoint outside = NSMakePoint(-25, -25);
    NSEvent *drag = LocalMouse(w, NSEventTypeLeftMouseDragged, outside);
    NSEvent *up = LocalMouse(w, NSEventTypeLeftMouseUp, outside);
    dispatch_queue_t sender = dispatch_queue_create("popbar.smoke.tracking", DISPATCH_QUEUE_SERIAL);
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 20 * NSEC_PER_MSEC), sender, ^{[NSApp postEvent:drag atStart:NO];});
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 65 * NSEC_PER_MSEC), sender, ^{[NSApp postEvent:up atStart:NO];});
    initialPointer = outside;
    [a mouseDown:LocalMouse(w, NSEventTypeLeftMouseDown, p)];
    assert(!NSApp.active);
    assert(pb_panel_take_click(panel) == -1);

    // Opening directly under pointer shows pill immediately.
    initialPointer = p;
    pb_panel_hide(panel);
    pb_panel_show(panel, x, y, &style, items, 3);
    bar = w.contentView;
    assert(HoverPill(bar).opacity == 1.0);
    NSButton *underPointer = ActionButtons(bar)[0];
    assert(fabs(Glyph(underPointer).transform.m11 - (reduced ? 1.0 : 1.05)) < .001);

    // Custom material mode skips NSVisualEffectView backdrop.
    PBStyle custom = style;
    custom.material_mode = 2;
    pb_panel_hide(panel);
    pb_panel_show(panel, x, y, &custom, items, 3);
    assert([w.contentView valueForKey:@"backdropView"] == nil);

    // Dismiss + immediate reopen generation guard test.
    pb_panel_dismiss(panel);
    pb_panel_show(panel, x, y, &style, items, 3);
    Drain(0.15);
    assert(w.visible && w.alphaValue == 1.0 && !w.ignoresMouseEvents);

    object_setClass(w, orig);
}

static void (^afterSetFrame)(void);
static void (^afterOrderOut)(void);

static void AssertReentrantOrdering(void *panel, NSPanel *window, double x, double y,
                                    PBStyle *style, PBItem *items) {
    Class original = object_getClass(window);
    Class observed = objc_allocateClassPair(original, "PBPanelSmokeObservedWindow", 0);
    assert(observed);
    SEL setFrame = @selector(setFrame:display:);
    SEL orderOut = @selector(orderOut:);
    Method setFrameMethod = class_getInstanceMethod(original, setFrame);
    Method orderOutMethod = class_getInstanceMethod(original, orderOut);
    void (*originalSetFrame)(id, SEL, NSRect, BOOL) = (void *)method_getImplementation(setFrameMethod);
    void (*originalOrderOut)(id, SEL, id) = (void *)method_getImplementation(orderOutMethod);
    IMP hookSetFrame = imp_implementationWithBlock(^(NSWindow *self, NSRect frame, BOOL display) {
        originalSetFrame(self, setFrame, frame, display);
        void (^callback)(void) = afterSetFrame;
        afterSetFrame = nil;
        if (callback) callback();
    });
    IMP hookOrderOut = imp_implementationWithBlock(^(NSWindow *self, id sender) {
        originalOrderOut(self, orderOut, sender);
        void (^callback)(void) = afterOrderOut;
        afterOrderOut = nil;
        if (callback) callback();
    });
    assert(class_addMethod(observed, setFrame, hookSetFrame, method_getTypeEncoding(setFrameMethod)));
    assert(class_addMethod(observed, orderOut, hookOrderOut, method_getTypeEncoding(orderOutMethod)));
    objc_registerClassPair(observed);
    object_setClass(window, observed);

    __block BOOL nested = NO;
    afterSetFrame = ^{
        nested = YES;
        pb_panel_hide(panel);
    };
    pb_panel_show(panel, x + 6, y, style, items, 2);
    assert(nested && !window.visible && window.contentView == nil && window.ignoresMouseEvents);

    pb_panel_show(panel, x, y, style, items, 2);
    NSView *previous = window.contentView;
    nested = NO;
    afterOrderOut = ^{
        nested = YES;
        pb_panel_show(panel, x + 6, y, style, items, 2);
    };
    pb_panel_hide(panel);
    assert(nested && window.visible && window.contentView != nil && window.contentView != previous);
    assert(!window.ignoresMouseEvents && pb_panel_take_click(panel) == -1);
    object_setClass(window, original);
}

static BOOL ForceReduceMotion(id self, SEL selector) {
    (void)self;
    (void)selector;
    return YES;
}

static int wakeCount = 0;
static void TestWake(void *ctx) {
    (void)ctx;
    wakeCount += 1;
}

int main(int argc, char **argv) {
    BOOL forceReduceMotion = argc == 2 && strcmp(argv[1], "--reduce-motion") == 0;
    if (argc != 1 && !forceReduceMotion) {
        fprintf(stderr, "Usage: %s [--reduce-motion]\n", argv[0]);
        return 2;
    }
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [app finishLaunching];
        // Drain any initial launch AppKitDefined activation queued by WindowServer before creating the panel.
        Drain(0.10);
        if (app.active) [app deactivate];
        NSWorkspace *workspace = NSWorkspace.sharedWorkspace;
        pid_t before = workspace.frontmostApplication.processIdentifier;
        Method reduceMotionGetter = class_getInstanceMethod(object_getClass(workspace),
            @selector(accessibilityDisplayShouldReduceMotion));
        IMP originalGetter = NULL;
        if (forceReduceMotion) {
            assert(reduceMotionGetter);
            originalGetter = method_setImplementation(reduceMotionGetter, (IMP)ForceReduceMotion);
        }
        BOOL reduceMotion = workspace.accessibilityDisplayShouldReduceMotion;
        assert(!forceReduceMotion || reduceMotion);
        NSScreen *primary = NSScreen.screens.firstObject;
        assert(primary != nil);
        NSRect visible = primary.visibleFrame;
        double x = NSMinX(visible) - NSMinX(primary.frame) + 22;
        double y = NSMaxY(primary.frame) - NSMaxY(visible) + 22;
        void *panel = pb_panel_create();
        assert(panel);
        pb_panel_set_wake(panel, TestWake, NULL);

        PBStyle style = {28, 7, 13.5, 14, 6, 6, 0xf6f6f8ff, 0x1c1c1eff, 0x007affff, 0xffffffff, 0xffffffff, 1, 0, 0, 0, 0.96};
        PBItem items[] = {{"Test", "magnifyingglass", 90, 1}, {"Unavailable", "scissors", 116, 0}};
        pb_panel_show(panel, x, y, &style, items, 2);
        NSPanel *window = (__bridge NSPanel *)panel;
        assert(!app.active);
        assert(window.visible && !window.keyWindow && !window.mainWindow);
        assert(window.styleMask & NSWindowStyleMaskNonactivatingPanel);
        assert(window.collectionBehavior & NSWindowCollectionBehaviorFullScreenAuxiliary);
        assert(NSWidth(window.frame) == 206 && NSHeight(window.frame) == 28);
        assert(NSMinX(window.frame) == NSMinX(visible) + 22);
        assert(NSMaxY(window.frame) == NSMaxY(visible) - 22);
        assert(!window.ignoresMouseEvents && window.alphaValue == 1 && pb_panel_take_click(panel) == -1);
        NSView *first = window.contentView;
        AssertRim(first);
        NSArray<NSButton *> *btns = ActionButtons(first);
        NSButton *on = btns[0], *off = btns[1];
        assert([on acceptsFirstMouse:nil] && ![off acceptsFirstMouse:nil]);
        assert([first hitTest:NSMakePoint(0, 0)] == nil);
        assert([first hitTest:NSMakePoint(1, NSMidY(on.frame))] == on);
        ClickLocally(app, on, NSMakePoint(1, NSMidY(on.frame)));
        assert(!app.active);
        assert(wakeCount >= 1);
        assert(pb_panel_take_click(panel) == 0 && pb_panel_take_click(panel) == -1);
        [off mouseDown:LocalMouse(window, NSEventTypeLeftMouseDown, NSMakePoint(NSMidX(off.frame), NSMidY(off.frame)))];
        assert(pb_panel_take_click(panel) == -1);
        ClickLocally(app, on, NSMakePoint(NSMidX(on.frame), NSMidY(on.frame)));
        assert(pb_panel_take_click(panel) == 0 && pb_panel_take_click(panel) == -1);
        // The second half of a double click chooses nothing.
        [on mouseDown:[NSEvent mouseEventWithType:NSEventTypeLeftMouseDown location:NSMakePoint(NSMidX(on.frame), NSMidY(on.frame))
            modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:window.windowNumber
            context:nil eventNumber:2 clickCount:2 pressure:1]];
        assert(pb_panel_take_click(panel) == -1);
        AssertPressAndRelease(on, reduceMotion);

        PBStyle passive = style;
        passive.passive = 1;
        pb_panel_show(panel, x, y, &passive, items, 1);
        assert(window.visible && window.ignoresMouseEvents && pb_panel_take_click(panel) == -1);
        assert([window.contentView.subviews.lastObject isKindOfClass:NSTextField.class]);
        AssertRim(window.contentView);
        [on mouseDown:LocalMouse(window, NSEventTypeLeftMouseDown, NSMakePoint(NSMidX(on.frame), NSMidY(on.frame)))];
        assert(pb_panel_take_click(panel) == -1);

        pb_panel_hide(panel);
        assert(!window.visible && window.ignoresMouseEvents && pb_panel_take_click(panel) == -1);
        pb_panel_show(panel, x, y, &style, items, 2);
        NSView *reopened = window.contentView;
        assert(window.visible && !window.ignoresMouseEvents && reopened != first);
        assert(!app.active);
        AssertMotion(panel, window, x, y, style, reduceMotion);
        assert(!app.active);
        AssertReentrantOrdering(panel, window, x, y, &style, items);
        assert(!app.active);
        pb_panel_hide(panel);
        assert(!window.visible && window.ignoresMouseEvents && pb_panel_take_click(panel) == -1);
        if (app.active || workspace.frontmostApplication.processIdentifier != before) {
            fprintf(stderr, "Focus changed: app.active=%d before=%d now=%d (%s)\n",
                    app.active, before, workspace.frontmostApplication.processIdentifier,
                    workspace.frontmostApplication.localizedName.UTF8String ?: "?");
        }
        assert(!app.active && workspace.frontmostApplication.processIdentifier == before);
        pb_panel_destroy(panel);
        if (originalGetter) method_setImplementation(reduceMotionGetter, originalGetter);
        printf("native panel: vibrancy glass, sliding hover pill, wake, rim, press/release, placement, focus, passive, dismiss+reopen and nested ordering OK (Reduce Motion: %s)\n",
               forceReduceMotion ? "on, process-local override" : (reduceMotion ? "on" : "off"));
    }
    return 0;
}
