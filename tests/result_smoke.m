// Local AppKit smoke test for the AI result panel. Buttons are clicked inside this
// process; no system input is posted, no network is used and the clipboard is left
// alone. Run in a GUI session; pass a folder to also write pictures of each state.
#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#include "../src/result_panel.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <string.h>

static int wakes;
static void Wake(void *context) { assert(context == &wakes); ++wakes; }

static void Drain(double seconds) {
    CFTimeInterval until = CACurrentMediaTime() + seconds;
    do {
        NSEvent *event = [NSApp nextEventMatchingMask:NSEventMaskAppKitDefined | NSEventMaskApplicationDefined
            untilDate:[NSDate dateWithTimeIntervalSinceNow:.002] inMode:NSDefaultRunLoopMode dequeue:YES];
        if (event) [NSApp sendEvent:event];
    } while (CACurrentMediaTime() < until);
    [CATransaction flush];
}

static NSButton *Named(NSPanel *panel, NSString *title) {
    for (NSView *view in panel.contentView.subviews) {
        if (![view isKindOfClass:NSButton.class]) continue;
        NSButton *button = (NSButton *)view;
        if ([button.title isEqualToString:title] || [button.accessibilityLabel isEqualToString:title]) return button;
    }
    return nil;
}

static void Snapshot(NSPanel *panel, const char *folder, NSString *name) {
    if (!folder) return;
    NSView *view = panel.contentView;
    [view layoutSubtreeIfNeeded];
    [view displayIfNeeded];
    [CATransaction flush];
    NSInteger w = (NSInteger)NSWidth(view.bounds) * 2, h = (NSInteger)NSHeight(view.bounds) * 2;
    NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:w pixelsHigh:h
        bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace
        bytesPerRow:0 bitsPerPixel:0];
    rep.size = view.bounds.size;
    // Layers only: the live blur behind the window belongs to the window server.
    NSGraphicsContext *context = [NSGraphicsContext graphicsContextWithBitmapImageRep:rep];
    CGContextRef cg = context.CGContext;
    CGContextSetGrayFillColor(cg, 0.5, 1);
    CGContextFillRect(cg, view.bounds);
    [view.layer renderInContext:cg];
    [context flushGraphics];
    NSString *path = [[NSString stringWithUTF8String:folder] stringByAppendingPathComponent:name];
    [[rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:path atomically:YES];
}

int main(int argc, const char **argv) {
    @autoreleasepool {
        const char *folder = argc > 1 ? argv[1] : NULL;
        [NSApplication sharedApplication];
        NSApp.activationPolicy = NSApplicationActivationPolicyAccessory;
        PBResultContent dark = {
            .title = "改写", .destination = "发送到 api.deepseek.com · deepseek-chat", .text = "", .note = "等待回应…",
            .background = 0x262624FF, .border = 0xFFFFFF30, .foreground = 0xFAF9F5FF,
            .accent = 0xD97757FF, .accent_text = 0x26120AFF, .material_mode = 1, .opacity = 0.96, .dim = 1,
            .phase = PBResultWaiting,
        };
        PBResultButton running[] = {{"替换", 1, 0, 1}, {"拷贝", 2, 0, 0}, {"停止", 4, 1, 0}};
        PBResultButton finished[] = {{"替换", 1, 1, 1}, {"拷贝", 2, 1, 0}, {"重试", 3, 1, 0}};
        PBResultButton tabs[] = {{"翻译", 100, 1, 0}, {"改写", 101, 1, 1}, {"总结", 102, 1, 0}, {"解释", 103, 1, 0}};
        dark.tabs = tabs;
        dark.tab_count = 4;
        void *handle = pb_result_create(Wake, &wakes);
        NSPanel *panel = (__bridge NSPanel *)handle;
        assert(!panel.visible && !panel.canBecomeKeyWindow && !panel.canBecomeMainWindow);
        assert(!panel.hidesOnDeactivate && panel.movableByWindowBackground);
        assert(panel.styleMask & NSWindowStyleMaskNonactivatingPanel);

        pb_result_update(handle, &dark, running, 3);
        NSRect screen = NSScreen.screens.firstObject.visibleFrame;
        double full = NSMaxY(NSScreen.screens.firstObject.frame);
        double top = full - NSMaxY(screen) + 40;
        pb_result_show(handle, NSMinX(screen) + 60, top, 0);
        Drain(0.5);
        assert(panel.visible && !panel.keyWindow && NSApp.keyWindow == nil);
        assert(fabs(NSWidth(panel.frame) - PB_RESULT_WIDTH) < 0.01);
        assert(fabs(full - NSMaxY(panel.frame) - top) < 0.6);
        Snapshot(panel, folder, @"waiting-dark.png");

        // A disabled button does nothing; an enabled one reports once and wakes the app.
        [Named(panel, @"替换") performClick:nil];
        assert(pb_result_take_click(handle) == -1 && wakes == 0);
        [Named(panel, @"停止") performClick:nil];
        assert(wakes == 1 && pb_result_take_click(handle) == 4 && pb_result_take_click(handle) == -1);

        // A growing answer keeps its top edge and buttons, and stops at the limit.
        NSButton *stop = Named(panel, @"停止");
        NSMutableString *text = [NSMutableString string];
        CGFloat last = 0;
        for (int i = 0; i < 60; ++i) {
            [text appendString:@"周末去看海，顺路逛一家书店。An answer grows steadily. "];
            dark.text = text.UTF8String;
            dark.note = "正在生成…";
            dark.dim = 0;
            dark.phase = PBResultWriting;
            pb_result_update(handle, &dark, running, 3);
            Drain(0.02);
            assert(NSHeight(panel.frame) >= last && NSHeight(panel.frame) <= PB_RESULT_MAX_HEIGHT);
            assert(fabs(full - NSMaxY(panel.frame) - top) < 0.6);
            last = NSHeight(panel.frame);
        }
        Drain(0.6);
        last = NSHeight(panel.frame);
        NSScrollView *scroll = [panel valueForKey:@"scroll"];
        assert(NSWidth(scroll.contentView.bounds) == NSWidth(scroll.frame));
        // The newest words are in view, and scrolling back to read is respected.
        CGFloat end = NSHeight(scroll.documentView.frame) - NSHeight(scroll.contentView.bounds);
        assert(end > 100 && fabs(NSMinY(scroll.contentView.bounds) - end) < 1);
        assert(last == PB_RESULT_MAX_HEIGHT && Named(panel, @"停止") == stop);
        Snapshot(panel, folder, @"long-dark.png");
        [scroll.contentView scrollToPoint:NSMakePoint(0, 40)];
        [text appendString:@"再来一段。"];
        dark.text = text.UTF8String;
        pb_result_update(handle, &dark, running, 3);
        Drain(0.5);
        assert(fabs(NSMinY(scroll.contentView.bounds) - 40) < 1);
        scroll = nil;

        // Once moved, it stays where the person put it.
        [panel setFrameOrigin:NSMakePoint(NSMinX(panel.frame) + 90, NSMinY(panel.frame) - 30)];
        NSPoint corner = NSMakePoint(NSMinX(panel.frame), NSMaxY(panel.frame));
        dark.text = "周末去看海，回来时顺路逛逛书店。";
        dark.note = "15 字";
        dark.phase = PBResultDone;
        pb_result_update(handle, &dark, finished, 3);
        Drain(0.9);
        assert(fabs(NSMinX(panel.frame) - corner.x) < 0.6 && fabs(NSMaxY(panel.frame) - corner.y) < 0.6);
        assert(NSHeight(panel.frame) < last && Named(panel, @"停止") == nil);
        Snapshot(panel, folder, @"done-dark.png");
        [Named(panel, @"替换") performClick:nil];
        assert(pb_result_take_click(handle) == 1);
        // Another command for the same text: one click, and the capsule moves to it.
        [Named(panel, @"总结") performClick:nil];
        assert(pb_result_take_click(handle) == 102);
        tabs[1].primary = 0;
        tabs[2].primary = 1;
        dark.title = "总结";
        pb_result_update(handle, &dark, finished, 3);
        NSView *capsule = [panel valueForKey:@"tabCapsule"];
        assert(NSEqualRects(capsule.frame, Named(panel, @"总结").frame));
        capsule = nil;
        pb_result_confirm(handle, 2);
        Drain(0.4);
        Snapshot(panel, folder, @"copied-dark.png");
        Drain(1.3);

        PBResultContent light = dark;
        light.background = 0xFAF9F5FF;
        light.border = 0x00000020;
        light.foreground = 0x1F1E1DFF;
        light.accent = 0xD97757FF;
        light.accent_text = 0x26120AFF;
        light.material_mode = 0;
        PBResultButton many[8];
        char names[8][40];
        for (int i = 0; i < 8; ++i) {
            snprintf(names[i], sizeof names[i], "很长的命令名称%d", i + 1);
            many[i] = (PBResultButton){names[i], 100 + i, 1, i == 7};
        }
        light.tabs = many;
        light.tab_count = 8;
        light.title = "一个名字特别特别长、长到放不下的命令名称示例一个名字特别特别长";
        light.destination = "发送到 a-very-long-gateway-host-name.example.internal · provider/some-long-model-name-2026";
        light.text = "第一行\n第二行\n\n— 结果不完整：连接中断";
        light.phase = PBResultProblem;
        light.note = "未替换，结果已拷贝：原文已改变，请重新选择文字";
        pb_result_update(handle, &light, finished, 3);
        Drain(0.6);
        Snapshot(panel, folder, @"note-light.png");
        // Only as many as fit, and always the one on show.
        assert(Named(panel, @"很长的命令名称8") && !Named(panel, @"很长的命令名称7"));
        assert(NSMaxX(Named(panel, @"很长的命令名称8").frame) <= PB_RESULT_WIDTH - 10);
        for (NSView *view in panel.contentView.subviews) {
            if ([view isKindOfClass:NSTextField.class]) {
                assert(NSMaxX(view.frame) <= NSMinX(Named(panel, @"关闭").frame) ||
                       NSMinY(view.frame) < 54);
                for (NSString *title in @[@"替换", @"拷贝", @"重试"]) {
                    assert(!NSIntersectsRect(view.frame, Named(panel, title).frame));
                }
            }
        }

        // Upward panels keep the bottom edge, the one beside the selection.
        pb_result_show(handle, NSMinX(screen) + 60, top + 500, 1);
        double bottom = NSMinY(panel.frame);
        light.text = text.UTF8String;
        pb_result_update(handle, &light, finished, 3);
        Drain(0.7);
        assert(fabs(NSMinY(panel.frame) - bottom) < 0.6 && NSHeight(panel.frame) == PB_RESULT_MAX_HEIGHT);

        // Dismissing hides it, drops the text and ignores late clicks.
        [Named(panel, @"关闭") performClick:nil];
        assert(pb_result_take_click(handle) == PB_RESULT_CLOSE);
        pb_result_dismiss(handle);
        [Named(panel, @"拷贝") performClick:nil];
        assert(pb_result_take_click(handle) == -1);
        Drain(0.5);
        assert(!panel.visible);
        for (NSString *key in @[@"flowLight", @"bloom", @"sheen"]) {
            assert([[panel valueForKey:key] animationKeys].count == 0);
        }
        assert([panel valueForKey:@"ticker"] == nil);
        NSTextView *body = [panel valueForKey:@"body"];
        assert(body.string.length == 0);
        // Reopening right after a dismissal must win over its fade.
        pb_result_update(handle, &dark, finished, 3);
        pb_result_show(handle, NSMinX(screen) + 60, top, 0);
        pb_result_dismiss(handle);
        pb_result_update(handle, &dark, finished, 3);
        pb_result_show(handle, NSMinX(screen) + 60, top, 0);
        Drain(0.4);
        assert(panel.visible && panel.alphaValue == 1 && body.string.length > 0);
        panel = nil;
        body = nil;
        stop = nil;
        pb_result_destroy(handle);
        puts("result panel ok");
    }
    return 0;
}
