// Local AppKit smoke test. No input is posted, no Accessibility grant is
// needed, and the clipboard is not read or written. Run in a GUI session.
#import <AppKit/AppKit.h>
#include "../src/popup_panel.h"
#include <assert.h>
#include <stdio.h>

int main(void) {
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [app finishLaunching];
        pid_t before = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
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
        assert(!window.ignoresMouseEvents && pb_panel_take_click(panel) == -1);
        NSButton *on = (NSButton *)window.contentView.subviews[0];
        NSButton *off = (NSButton *)window.contentView.subviews[1];
        assert([on acceptsFirstMouse:nil] && ![off acceptsFirstMouse:nil]);
        [off performClick:nil];
        assert(pb_panel_take_click(panel) == -1);
        [on performClick:nil];
        assert(pb_panel_take_click(panel) == 0 && pb_panel_take_click(panel) == -1);
        assert(!app.active && NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier == before);
        style.passive = 1;
        pb_panel_show(panel, x, y, &style, items, 1);
        assert(window.visible && window.ignoresMouseEvents && pb_panel_take_click(panel) == -1);
        pb_panel_hide(panel);
        assert(!window.visible && pb_panel_take_click(panel) == -1);
        pb_panel_destroy(panel);
        puts("native panel: placement, visibility, focus, button dispatch and passive result OK");
    }
    return 0;
}
