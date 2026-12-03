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

static void AssertRim(NSView *content, BOOL animates) {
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
    CABasicAnimation *animation = (CABasicAnimation *)[rim animationForKey:@"popbar.rimSettle"];
    if (animates) {
        assert(rim.animationKeys.count == 1 && [animation.keyPath isEqualToString:@"opacity"]);
        assert(fabs(animation.duration - 0.09) < 0.001);
    } else {
        assert(rim.animationKeys.count == 0);
    }
}

static CALayer *ButtonHighlight(NSButton *button) {
    return button.layer.sublayers.firstObject;
}

static void AssertPressAndRelease(NSButton *button, BOOL reduceMotion) {
    CALayer *fill = ButtonHighlight(button);
    [button highlight:YES];
    assert(button.highlighted && fabs(fill.opacity - 0.82) < 0.001);
    assert(fill.animationKeys.count == 0 && CATransform3DIsIdentity(fill.transform));
    [button highlight:NO];
    assert(!button.highlighted && (fill.opacity == 0 || fill.opacity == 1));
    CABasicAnimation *release = (CABasicAnimation *)[fill animationForKey:@"popbar.release"];
    if (reduceMotion) {
        assert(fill.animationKeys.count == 0);
    } else {
        assert(fill.animationKeys.count == 1 && [release.keyPath isEqualToString:@"opacity"]);
        assert(fabs(release.duration - 0.08) < 0.001);
    }
    [button highlight:YES];
    assert(button.highlighted && fabs(fill.opacity - 0.82) < 0.001 && fill.animationKeys.count == 0);
    [button highlight:NO];
    for (NSView *ink in button.subviews) AssertStationary(ink.layer);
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
        AssertRim(first, !reduceMotion);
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
        AssertRim(window.contentView, NO);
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
