#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <objc/runtime.h>
#include "status_item.h"

@interface PBStatusController : NSObject <NSMenuDelegate>
@property(nonatomic, weak) NSWindow *window;
@property(nonatomic, strong) NSStatusItem *item;
@property(nonatomic, strong) NSMenuItem *modeItem;
@property(nonatomic, strong) id activationObserver;
@property(nonatomic) void (*wake)(void *);
@property(nonatomic) void *context;
@property(nonatomic) int32_t command;
@property(nonatomic) BOOL menuOpen;
@property(nonatomic) NSTimeInterval createdAt;
- (void)selectItem:(NSMenuItem *)sender;
@end

@implementation PBStatusController
- (void)selectItem:(NSMenuItem *)sender {
    _command = (int32_t)sender.tag;
    if (_wake) _wake(_context);
}

- (void)menuWillOpen:(NSMenu *)menu {
    (void)menu;
    _menuOpen = YES;
}

- (void)menuDidClose:(NSMenu *)menu {
    (void)menu;
    _menuOpen = NO;
}
@end

static char PBStatusControllerKey;

static void PBRequestOpen(PBStatusController *controller) {
    if (!controller) return;
    controller.command = PBStatusOpen;
    if (controller.wake) controller.wake(controller.context);
}

// winit's application delegate has no reopen handler, so a Dock-icon click on
// an app that is already active (for example after minimizing the window)
// would otherwise do nothing. Add the standard delegate method to winit's own
// delegate class at runtime and leave every other callback untouched.
static void PBInstallReopenHandler(PBStatusController *controller) {
    id delegate = NSApp.delegate;
    if (!delegate) return;
    objc_setAssociatedObject(delegate, &PBStatusControllerKey, controller,
                             OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    Class cls = object_getClass(delegate);
    SEL sel = @selector(applicationShouldHandleReopen:hasVisibleWindows:);
    if (class_respondsToSelector(cls, sel)) return;
    IMP imp = imp_implementationWithBlock(^BOOL(id target, NSApplication *sender, BOOL visible) {
        (void)target;
        (void)sender;
        (void)visible;
        PBRequestOpen(objc_getAssociatedObject(NSApp.delegate, &PBStatusControllerKey));
        return NO;
    });
    class_addMethod(cls, sel, imp, "c@:@c");
}

static NSImage *PBStatusImage(void) {
    // Independent one-color template: clipped upper corner, inset fold and
    // open V at the bottom. AppKit supplies the light/dark menu-bar tint.
    NSImage *image = [NSImage imageWithSize:NSMakeSize(18, 16) flipped:YES
        drawingHandler:^BOOL(NSRect bounds) {
            CGFloat sx = NSWidth(bounds) / 18.0;
            CGFloat sy = NSHeight(bounds) / 16.0;
            NSPoint (^point)(CGFloat, CGFloat) = ^NSPoint(CGFloat x, CGFloat y) {
                return NSMakePoint(NSMinX(bounds) + x * sx, NSMinY(bounds) + y * sy);
            };
            [NSColor.blackColor setFill];
            NSBezierPath *mark = [NSBezierPath bezierPath];
            [mark moveToPoint:point(4, 1)];
            [mark lineToPoint:point(10, 1)];
            [mark lineToPoint:point(14, 5)];
            [mark lineToPoint:point(14, 15)];
            [mark lineToPoint:point(9, 11.5)];
            [mark lineToPoint:point(4, 15)];
            [mark closePath];
            // Cut an L below the angled edge without relying on a second color.
            [mark moveToPoint:point(9, 2.2)];
            [mark lineToPoint:point(10, 2.2)];
            [mark lineToPoint:point(10, 5)];
            [mark lineToPoint:point(12.8, 5)];
            [mark lineToPoint:point(12.8, 6)];
            [mark lineToPoint:point(9, 6)];
            [mark closePath];
            mark.windingRule = NSWindingRuleEvenOdd;
            [mark fill];
            return YES;
        }];
    image.template = YES;
    return image;
}

static NSImage *PBMenuSymbol(NSString *name) {
    if (@available(macOS 11.0, *)) {
        NSImage *image = [NSImage imageWithSystemSymbolName:name
                                   accessibilityDescription:nil];
        image.size = NSMakeSize(16, 16);
        return image;
    }
    return nil;
}

static NSMenuItem *PBMenuItem(NSString *title, NSString *symbol, NSInteger command,
                              PBStatusController *controller) {
    NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:title
                                                 action:@selector(selectItem:) keyEquivalent:@""];
    item.target = controller;
    item.tag = command;
    item.image = PBMenuSymbol(symbol);
    return item;
}

void *pb_status_create(void *ns_view, void (*wake)(void *), void *context) {
    @autoreleasepool {
        NSWindow *window = ((__bridge NSView *)ns_view).window;
        if (!window) return NULL;
        PBStatusController *controller = [PBStatusController new];
        controller.window = window;
        controller.wake = wake;
        controller.context = context;
        NSStatusItem *item = [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
        NSStatusBarButton *button = item.button;
        if (!button) {
            if (item) [NSStatusBar.systemStatusBar removeStatusItem:item];
            return NULL;
        }
        controller.item = item;
        button.image = PBStatusImage();
        button.imagePosition = NSImageOnly;
        button.toolTip = @"PopBar";
        [button setAccessibilityLabel:@"PopBar"];
        NSMenu *menu = [[NSMenu alloc] initWithTitle:@"PopBar"];
        [menu addItem:PBMenuItem(@"打开 PopBar", @"macwindow", PBStatusOpen, controller)];
        NSMenuItem *settings = PBMenuItem(@"设置…", @"gearshape", PBStatusSettings, controller);
        settings.keyEquivalent = @",";
        [menu addItem:settings];
        [menu addItem:NSMenuItem.separatorItem];
        controller.modeItem = PBMenuItem(@"仅在菜单栏显示", @"menubar.rectangle",
                                         PBStatusToggleMode, controller);
        [menu addItem:controller.modeItem];
        [menu addItem:NSMenuItem.separatorItem];
        [menu addItem:PBMenuItem(@"退出 PopBar", @"power", PBStatusQuit, controller)];
        menu.delegate = controller;
        item.menu = menu;
        // Let the system remember the item's place if the person ⌘-drags it.
        item.autosaveName = @"PopBarStatusItem";
        controller.createdAt = NSProcessInfo.processInfo.systemUptime;
        // With no Dock icon, activating PopBar from Finder, Spotlight or the
        // app switcher must bring the hidden main window back. The status menu
        // itself opens its own menu, so it is skipped while it is tracking.
        __weak PBStatusController *weakController = controller;
        controller.activationObserver =
            [NSNotificationCenter.defaultCenter
                addObserverForName:NSApplicationDidBecomeActiveNotification
                            object:nil
                             queue:NSOperationQueue.mainQueue
                        usingBlock:^(NSNotification *note) {
                            (void)note;
                            PBStatusController *strong = weakController;
                            if (!strong || strong.menuOpen) return;
                            if (NSProcessInfo.processInfo.systemUptime -
                                    strong.createdAt < 2.0) {
                                return;
                            }
                            NSWindow *main = strong.window;
                            if (!main) return;
                            // winit has no reopen handler, so a click on the Dock
                            // icon must restore a window the person minimized.
                            if (main.miniaturized) {
                                [main deminiaturize:nil];
                                [main makeKeyAndOrderFront:nil];
                                return;
                            }
                            // Already showing: a Dock-icon click in regular mode.
                            if (main.alphaValue > 0.5 && !main.ignoresMouseEvents &&
                                main.visible) {
                                return;
                            }
                            strong.command = PBStatusOpen;
                            if (strong.wake) strong.wake(strong.context);
                        }];
        PBInstallReopenHandler(controller);
        return (__bridge_retained void *)controller;
    }
}

void pb_status_destroy(void *handle) {
    @autoreleasepool {
        PBStatusController *controller = (__bridge_transfer PBStatusController *)handle;
        if (controller.activationObserver) {
            [NSNotificationCenter.defaultCenter removeObserver:controller.activationObserver];
        }
        if (NSApp.delegate) {
            objc_setAssociatedObject(NSApp.delegate, &PBStatusControllerKey, nil,
                                     OBJC_ASSOCIATION_RETAIN_NONATOMIC);
        }
        if (controller.item) [NSStatusBar.systemStatusBar removeStatusItem:controller.item];
    }
}

uint32_t pb_status_set_mode(void *handle, uint32_t only) {
    @autoreleasepool {
        PBStatusController *controller = (__bridge PBStatusController *)handle;
        if (!controller.item || !controller.window) return 0;
        // The item usually is visible already; making it visible explicitly
        // keeps the mode switch from failing while the menu bar is settling.
        if (only) controller.item.visible = YES;
        NSApplicationActivationPolicy policy = only ? NSApplicationActivationPolicyAccessory
                                                     : NSApplicationActivationPolicyRegular;
        if (NSApp.activationPolicy != policy && ![NSApp setActivationPolicy:policy]) return 0;
        controller.modeItem.state = only ? NSControlStateValueOn : NSControlStateValueOff;
        [controller.window standardWindowButton:NSWindowMiniaturizeButton].enabled = !only;
        return 1;
    }
}

uint32_t pb_status_placed(void *handle) {
    @autoreleasepool {
        PBStatusController *controller = (__bridge PBStatusController *)handle;
        NSStatusBarButton *button = controller.item.button;
        NSWindow *window = button.window;
        // When the menu bar is full, macOS parks the item's window off screen
        // (observed at y = -33, height 33) and leaves it with no screen.
        if (!window || !window.screen) return 0;
        NSRect frame = window.frame;
        NSRect screen = window.screen.frame;
        if (NSIsEmptyRect(NSIntersectionRect(frame, screen))) return 0;
        if (NSMaxY(frame) < NSMaxY(screen) - 60.0) return 0;
        return 1;
    }
}

int32_t pb_status_take_command(void *handle) {
    PBStatusController *controller = (__bridge PBStatusController *)handle;
    int32_t command = controller.command;
    controller.command = 0;
    return command;
}

void pb_status_prepare_hidden_start(void *handle) {
    @autoreleasepool {
        PBStatusController *controller = (__bridge PBStatusController *)handle;
        // eframe orders the root window forward after the first painted frame.
        // Keep it transparent and click-through until the user opens it.
        controller.window.alphaValue = 0;
        controller.window.ignoresMouseEvents = YES;
    }
}

void pb_status_open_window(void *handle) {
    @autoreleasepool {
        PBStatusController *controller = (__bridge PBStatusController *)handle;
        NSWindow *window = controller.window;
        if (!window) return;
        BOOL reduceMotion =
            NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;
        BOOL fadeIn = !reduceMotion && window.alphaValue < 0.999;
        window.alphaValue = fadeIn ? 0.0 : 1.0;
        window.ignoresMouseEvents = NO;
        if (window.miniaturized) [window deminiaturize:nil];
        [window makeKeyAndOrderFront:nil];
        if (fadeIn) {
            [NSAnimationContext runAnimationGroup:^(NSAnimationContext *context) {
                context.duration = 0.18;
                context.timingFunction =
                    [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
                window.animator.alphaValue = 1.0;
            } completionHandler:^{
                window.alphaValue = 1.0;
            }];
        }
        // Activating only here, in response to the user's status menu command,
        // avoids stealing focus from an app during text selection.
        if (@available(macOS 14.0, *)) {
            [NSApp activate];
        } else {
            [NSApp activateIgnoringOtherApps:YES];
        }
    }
}

void pb_restore_regular_activation(void) {
    @autoreleasepool { [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular]; }
}
