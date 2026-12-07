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
    assert(rim.animationKeys.count == 0); // Decoration moves, never the panel outline.
}

static CALayer *ButtonHighlight(NSButton *b) { return [b valueForKey:@"hoverLayer"]; }
static CALayer *Glyph(NSButton *b) { return ((NSImageView *)[b valueForKey:@"glyphView"]).layer; }
static CABasicAnimation *Anim(CALayer *layer, NSString *key, NSString *path, double duration) {
    CABasicAnimation *a = (id)[layer animationForKey:key];
    assert([a isKindOfClass:CABasicAnimation.class] && [a.keyPath isEqualToString:path]);
    assert(fabs(a.duration-duration) < 0.0001 && !a.autoreverses && a.repeatCount == 0);
    return a;
}
static void AssertFixedInk(NSButton *b) {
    AssertStationary(b.layer);
    for (NSView *v in b.subviews) if ([v isKindOfClass:NSTextField.class]) AssertStationary(v.layer);
}
static void Drain(double secs) {
    // This command-line test does not run NSApplication.run. Service AppKit's
    // display/CA completion events too, without dispatching unrelated input.
    CFTimeInterval until=CACurrentMediaTime()+secs;
    do {
        [NSApp updateWindows]; [CATransaction flush];
        NSEvent *e=[NSApp nextEventMatchingMask:NSEventMaskAppKitDefined|NSEventMaskApplicationDefined
            untilDate:[NSDate dateWithTimeIntervalSinceNow:.001] inMode:NSDefaultRunLoopMode dequeue:YES];
        if (e) [NSApp sendEvent:e];
    } while (CACurrentMediaTime()<until);
    [CATransaction flush];
}

// Some macOS releases leave completed keys visible on the model layer until
// a later transaction. Check local CA time *and* the visible result; an expired
// finite key is not an active animation. A running/repeating one must fail.
static void AssertIdleInk(NSButton *b) {
    AssertFixedInk(b);
    CALayer *glyph=Glyph(b), *fill=ButtonHighlight(b);
    for (CALayer *l in @[glyph,fill]) for (NSString *key in l.animationKeys) {
        CAAnimation *a=[l animationForKey:key];
        assert(a.removedOnCompletion && !a.autoreverses && a.repeatCount==0 && a.repeatDuration==0 && a.speed==1);
        assert(a.beginTime>0 && [l convertTime:CACurrentMediaTime() fromLayer:nil]>=a.beginTime+a.duration);
    }
    assert(glyph.presentationLayer && fill.presentationLayer);
    assert(CATransform3DEqualToTransform(glyph.presentationLayer.transform,glyph.transform));
    assert(fabs(glyph.presentationLayer.opacity-glyph.opacity)<.001 && fabs(fill.presentationLayer.opacity-fill.opacity)<.001);
}

static void AssertPressAndRelease(NSButton *button, BOOL reduceMotion) {
    CALayer *fill = ButtonHighlight(button);
    [button highlight:YES];
    assert(button.highlighted && fabs(fill.opacity - 0.82) < 0.001);
    assert(fill.animationKeys.count == 0 && CATransform3DIsIdentity(fill.transform));
    [button highlight:NO];
    assert(!button.highlighted && (fill.opacity == 0 || fill.opacity == 1));
    if (reduceMotion) assert(fill.animationKeys.count == 0 && Glyph(button).animationKeys.count == 0);
    else {
        CABasicAnimation *release = Anim(fill,@"popbar.fill",@"opacity",0.080);
        assert(fabs([release.fromValue doubleValue] - 0.82) < 0.001);
    }
    [button highlight:YES];
    assert(button.highlighted && fabs(fill.opacity - 0.82) < 0.001 && fill.animationKeys.count == 0);
    assert(CATransform3DIsIdentity(Glyph(button).transform) && Glyph(button).animationKeys.count == 0);
    [button highlight:NO];
    AssertFixedInk(button);
}

static NSEvent *LocalMouse(NSWindow *window, NSEventType type, NSPoint at) {
    return [NSEvent mouseEventWithType:type location:at modifierFlags:0
        timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:window.windowNumber
        context:nil eventNumber:1 clickCount:1 pressure:type == NSEventTypeLeftMouseDown ? 1 : 0];
}

static void ClickLocally(NSApplication *app, NSButton *button, NSPoint at) {
    // The native button's tracking loop consumes this application's queued up
    // event. No event is sent to the WindowServer or another application.
    NSWindow *window = button.window;
    [app postEvent:LocalMouse(window, NSEventTypeLeftMouseUp, at) atStart:YES];
    [button mouseDown:LocalMouse(window, NSEventTypeLeftMouseDown, at)];
}

// A private test subclass supplies an initial pointer position without moving
// the user's cursor (including the case where the bar opens under it).
static NSPoint initialPointer;
static NSPoint TestPointer(id self, SEL cmd) { (void)self; (void)cmd; return initialPointer; }
static void Move(NSButton *b, NSPoint pt) { [b mouseMoved:LocalMouse(b.window, NSEventTypeMouseMoved, pt)]; }
static void AssertMotion(void *panel, NSPanel *w, double x, double y, PBStyle style, BOOL reduced) {
    PBItem items[] = {{"搜索","magnifyingglass",72,1},{"拷贝","doc.on.doc",72,1},{"不可用","scissors",80,0}};
    Class orig = object_getClass(w), proxy = objc_allocateClassPair(orig,"PBMotionPointerWindow",0);
    SEL s = @selector(mouseLocationOutsideOfEventStream);
    assert(proxy && class_addMethod(proxy,s,(IMP)TestPointer,method_getTypeEncoding(class_getInstanceMethod(orig,s))));
    objc_registerClassPair(proxy); object_setClass(w,proxy); initialPointer = NSMakePoint(-40,-40);
    pb_panel_hide(panel); pb_panel_show(panel,x,y,&style,items,3);
    NSView *bar = w.contentView; NSArray *buttons = bar.subviews; NSButton *a=buttons[0], *b=buttons[1], *off=buttons[2];
    CALayer *g=Glyph(a), *fill=ButtonHighlight(a); assert(g && Glyph(b) && Glyph(off));
    CALayer *stroke=[bar valueForKey:@"selectionStroke"];
    if (reduced) assert(!stroke);
    else {
        assert(stroke.superlayer==bar.layer && stroke.opacity==0 && fabs(stroke.position.x-NSMidX(bar.bounds))<0.01);
        CABasicAnimation *grow=Anim(stroke,@"popbar.signatureExpand",@"bounds.size.width",.115);
        assert([grow.fromValue doubleValue]==8 && [grow.toValue doubleValue]==68);
        CAKeyframeAnimation *fade=(id)[stroke animationForKey:@"popbar.signatureFade"];
        assert([fade.keyPath isEqualToString:@"opacity"] && fabs(fade.duration-.160)<.0001);
        assert([fade.values.firstObject doubleValue]>.5 && [fade.values.lastObject doubleValue]==0);
    }
    for (NSButton *item in buttons) {
        AssertFixedInk(item); CALayer *ink=Glyph(item);
        assert(CATransform3DIsIdentity(ink.transform) && ink.opacity==1);
        if (!reduced && item.enabled) {
            CABasicAnimation *opacity=Anim(ink,@"popbar.glyphOpacity",@"opacity",0.120);
            CABasicAnimation *pose=Anim(ink,@"popbar.glyphPose",@"transform",0.120);
            assert(fabs([opacity.fromValue doubleValue]-.80)<.001 && [opacity.toValue doubleValue]==1);
            assert(fabs(fabs([pose.fromValue CATransform3DValue].m42)-1)<.001 && CATransform3DIsIdentity([pose.toValue CATransform3DValue]));
        } else assert(ink.animationKeys.count==0);
    }
    NSPoint p=NSMakePoint(NSMidX(a.frame),NSMidY(a.frame)), q=NSMakePoint(NSMidX(b.frame),NSMidY(b.frame));
    NSPoint c=NSMakePoint(CGRectGetMidX(g.bounds),CGRectGetMidY(g.bounds));
    NSPoint rest=[g convertPoint:c toLayer:g.superlayer]; NSRect hit=a.frame, panelFrame=w.frame;
    Drain(.24); assert(!stroke.superlayer); Move(a,p); assert(fill.opacity==1);
    NSPoint hover=[g convertPoint:c toLayer:g.superlayer];
    assert(fabs(rest.x-hover.x)<.001);
    if (reduced) { assert(CATransform3DIsIdentity(g.transform) && fill.animationKeys.count==0 && g.animationKeys.count==0); }
    else {
        Anim(g,@"popbar.glyphPose",@"transform",.100); Anim(fill,@"popbar.fill",@"opacity",.100);
        assert(fabs(g.transform.m11-1.06)<.001 && fabs(g.transform.m22-1.06)<.001);
        assert(fabs((hover.y-rest.y) - (g.superlayer.contentsAreFlipped ? -1 : 1))<.001);
    }
    assert(NSEqualRects(a.frame,hit) && NSEqualRects(w.frame,panelFrame) && [bar hitTest:p]==a); AssertFixedInk(a);
    // Reverse while the enter animation is in flight: start from a displayed
    // intermediate value, not the previous target. No queued/stacked keys.
    if (!reduced) {
        [CATransaction flush];
        NSDate *deadline=[NSDate dateWithTimeIntervalSinceNow:.090];
        while (fill.presentationLayer.opacity<=.001 && deadline.timeIntervalSinceNow>0) Drain(.002);
        float shown=fill.presentationLayer.opacity; assert(shown>0 && shown<1);
        Move(a,q); CABasicAnimation *leave=Anim(fill,@"popbar.fill",@"opacity",.075);
        assert([leave.fromValue floatValue]>0 && [leave.fromValue floatValue]<1);
    } else Move(a,q);
    Move(b,q); Move(off,q); Move(b,p); Move(a,p);
    assert(fill.opacity==1 && ButtonHighlight(b).opacity==0 && ButtonHighlight(off).opacity==0);
    assert(Glyph(off).animationKeys.count==0 && CATransform3DIsIdentity(Glyph(off).transform));
    Drain(.21); for (NSButton *btn in buttons) AssertIdleInk(btn);
    Drain(.065); for (NSButton *btn in buttons) AssertIdleInk(btn);
    AssertPressAndRelease(a,reduced);
    // Mouse-down inside, up outside: route the real AppKit drag tracking loop.
    NSPoint outside=NSMakePoint(-25,-25);
    NSEvent *drag=LocalMouse(w,NSEventTypeLeftMouseDragged,outside), *up=LocalMouse(w,NSEventTypeLeftMouseUp,outside);
    // AppKit may coalesce prequeued drag/up on entering its nested tracker.
    // Deliver in chronological order *during* tracking, to this app only.
    dispatch_queue_t sender=dispatch_queue_create("popbar.smoke.tracking",DISPATCH_QUEUE_SERIAL);
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW,20*NSEC_PER_MSEC),sender,^{[NSApp postEvent:drag atStart:NO];});
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW,65*NSEC_PER_MSEC),sender,^{[NSApp postEvent:up atStart:NO];});
    initialPointer=outside;
    [a mouseDown:LocalMouse(w,NSEventTypeLeftMouseDown,p)]; assert(pb_panel_take_click(panel)==-1);
    initialPointer=p; pb_panel_hide(panel); pb_panel_show(panel,x,y,&style,items,3);
    assert(![w.contentView valueForKey:@"selectionStroke"]);
    NSButton *underPointer=(id)w.contentView.subviews[0];
    assert(ButtonHighlight(underPointer).opacity==1 && ButtonHighlight(underPointer).animationKeys.count==0 && Glyph(underPointer).animationKeys.count==0);
    assert(fabs(Glyph(underPointer).transform.m11-(reduced ? 1:1.06))<.001);
    // Updating a visible bar must not replay the entrance on its neighbours.
    initialPointer = NSMakePoint(-40,-40); pb_panel_show(panel,x,y,&style,items,3);
    assert(![w.contentView valueForKey:@"selectionStroke"]);
    for (NSButton *btn in w.contentView.subviews) assert(Glyph(btn).animationKeys.count==0);
    pb_panel_hide(panel); pb_panel_show(panel,x,y,&style,items+2,1);
    assert(![w.contentView valueForKey:@"selectionStroke"]);
    style.passive = 1; pb_panel_hide(panel); pb_panel_show(panel,x,y,&style,items,1);
    assert(![w.contentView valueForKey:@"selectionStroke"]);
    style.passive = 0; pb_panel_hide(panel); pb_panel_show(panel,x,y,&style,items,3);
    CALayer *newStroke=[w.contentView valueForKey:@"selectionStroke"];
    assert(reduced || newStroke.superlayer==w.contentView.layer);
    Move((id)w.contentView.subviews[0],p); assert(!newStroke.superlayer);
    object_setClass(w,orig);
}

// Exercise true reentrancy at the AppKit calls without relying on a particular
// macOS release's notification timing. Only this window instance gets hooks.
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
    BOOL hasSetFrameHook = class_addMethod(observed, setFrame, hookSetFrame, method_getTypeEncoding(setFrameMethod));
    BOOL hasOrderOutHook = class_addMethod(observed, orderOut, hookOrderOut, method_getTypeEncoding(orderOutMethod));
    assert(hasSetFrameHook && hasOrderOutHook);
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
        NSWorkspace *workspace = NSWorkspace.sharedWorkspace;
        pid_t before = workspace.frontmostApplication.processIdentifier;
        Method reduceMotionGetter = class_getInstanceMethod(object_getClass(workspace),
            @selector(accessibilityDisplayShouldReduceMotion));
        IMP originalGetter = NULL;
        if (forceReduceMotion) {
            // Change this test process's getter, not a macOS setting.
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
        PBStyle style = {28, 7, 13.5, 14, 6, 6, 0xf6f6f8ff, 0x1c1c1eff, 0x007affff, 0xffffffff, 0xffffffff, 1, 0};
        PBItem items[] = {{"Test", "magnifyingglass", 90, 1}, {"Unavailable", "scissors", 116, 0}};
        pb_panel_show(panel, x, y, &style, items, 2);
        NSPanel *window = (__bridge NSPanel *)panel;
        assert(window.visible && !window.keyWindow && !window.mainWindow);
        assert(window.styleMask & NSWindowStyleMaskNonactivatingPanel);
        assert(window.collectionBehavior & NSWindowCollectionBehaviorFullScreenAuxiliary);
        assert(NSWidth(window.frame) == 206 && NSHeight(window.frame) == 28);
        assert(NSMinX(window.frame) == NSMinX(visible) + 22);
        assert(NSMaxY(window.frame) == NSMaxY(visible) - 22);
        assert(!window.ignoresMouseEvents && window.alphaValue == 1 && pb_panel_take_click(panel) == -1);
        NSView *first = window.contentView;
        AssertStationary(first.layer);
        AssertRim(first);
        NSButton *on = (NSButton *)first.subviews[0];
        NSButton *off = (NSButton *)first.subviews[1];
        assert([on acceptsFirstMouse:nil] && ![off acceptsFirstMouse:nil]);
        assert([first hitTest:NSMakePoint(0, 0)] == nil); // Outside the rounded rim.
        assert([first hitTest:NSMakePoint(1, NSMidY(on.frame))] == on); // Final-size hit region.
        ClickLocally(app, on, NSMakePoint(1, NSMidY(on.frame)));
        assert(pb_panel_take_click(panel) == 0 && pb_panel_take_click(panel) == -1);
        [off performClick:nil];
        assert(pb_panel_take_click(panel) == -1);
        [on performClick:nil];
        assert(pb_panel_take_click(panel) == 0 && pb_panel_take_click(panel) == -1);
        AssertPressAndRelease(on, reduceMotion);

        PBStyle passive = style;
        passive.passive = 1;
        pb_panel_show(panel, x, y, &passive, items, 1);
        assert(window.visible && window.ignoresMouseEvents && pb_panel_take_click(panel) == -1);
        assert(window.contentView.subviews.count == 1 &&
               [window.contentView.subviews.firstObject isKindOfClass:NSTextField.class]);
        AssertStationary(window.contentView.layer);
        AssertRim(window.contentView);
        [on performClick:nil]; // A stale mouse release from the old toolbar is inert.
        assert(pb_panel_take_click(panel) == -1);
        pb_panel_dismiss(panel);
        assert(!window.visible && window.ignoresMouseEvents && pb_panel_take_click(panel) == -1);
        pb_panel_show(panel, x, y, &style, items, 2);
        NSView *reopened = window.contentView;
        assert(window.visible && !window.ignoresMouseEvents && reopened != first);
        // Drain past the old deferred-dismiss deadline: a fresh show must survive.
        [CATransaction flush];
        [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.20]];
        assert(window.visible && window.contentView == reopened && !window.ignoresMouseEvents);
        AssertStationary(reopened.layer);
        AssertMotion(panel, window, x, y, style, reduceMotion);
        AssertReentrantOrdering(panel, window, x, y, &style, items);
        [(NSButton *)window.contentView.subviews.firstObject performClick:nil];
        pb_panel_hide(panel);
        assert(!window.visible && window.ignoresMouseEvents && pb_panel_take_click(panel) == -1);
        assert(!app.active && workspace.frontmostApplication.processIdentifier == before);
        pb_panel_destroy(panel);
        if (originalGetter) method_setImplementation(reduceMotionGetter, originalGetter);
        printf("native panel: first-frame click, fixed content, rim, press/release, placement, focus, passive, immediate reopen and nested ordering OK (Reduce Motion: %s)\n",
               forceReduceMotion ? "on, process-local override" : (reduceMotion ? "on" : "off"));
    }
    return 0;
}
