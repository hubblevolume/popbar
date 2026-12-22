// Reading a selection that an app does not report: ask the app to copy it, read the
// text, and put the clipboard back as it was. Keep in sync with borrow.rs.
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#include <stdint.h>
#include <string.h>

#ifndef PB_BOARD
#define PB_BOARD NSPasteboard.generalPasteboard  // the smoke test uses one of its own
#endif

enum { PBBorrowAllowed = 1, PBBorrowEager = 2, PBBorrowLines = 4, PBBorrowRemote = 8 };

static const NSUInteger PBMaxItems = 64, PBMaxTypes = 16, PBMaxBytes = 32 * 1024 * 1024;

static BOOL PBHasPrefix(NSString *text, NSArray<NSString *> *prefixes) {
    for (NSString *prefix in prefixes) {
        if ([text hasPrefix:prefix]) return YES;
    }
    return NO;
}

static uint32_t PBBorrowRules(NSString *app) {
    if (!app.length) return 0;
    // Copying there means files, cells or shapes, another computer, or a password.
    if (PBHasPrefix(app, @[
        @"com.apple.finder", @"com.apple.Passwords", @"com.apple.keychainaccess", @"com.apple.ScreenSharing",
        @"com.apple.iWork.Numbers", @"com.apple.loginwindow", @"com.apple.SecurityAgent",
        @"com.microsoft.Excel", @"com.microsoft.rdc", @"com.figma.", @"com.bohemiancoding.sketch",
        @"com.1password.", @"com.agilebits.", @"com.bitwarden.", @"org.keepassxc.", @"com.dashlane.",
        @"com.lastpass.", @"com.parallels.", @"com.vmware.", @"com.utmapp.", @"com.jumpdesktop.",
        @"com.netease.uuremote", @"com.oray.", @"com.teamviewer.", @"com.philandro.anydesk", @"com.carriez.rustdesk",
    ])) return 0;
    // Shows a Linux desktop as a picture and passes Command-C on to it.
    if ([app isEqualToString:@"io.github.lee-xeo.claude-cage"]) {
        return PBBorrowAllowed | PBBorrowEager | PBBorrowRemote;
    }
    // These draw their own text, so neither the pointer nor the menu says what is selected.
    if (PBHasPrefix(app, @[@"com.tencent.xinWeChat", @"com.tencent.WeWorkMac", @"com.tencent.qq"])) {
        return PBBorrowAllowed | PBBorrowEager;
    }
    // With nothing selected these copy the whole line.
    if (PBHasPrefix(app, @[@"com.jetbrains.", @"com.google.android.studio", @"com.sublimetext.", @"dev.zed.", @"com.microsoft.VSCode"])) {
        return PBBorrowAllowed | PBBorrowLines;
    }
    return PBBorrowAllowed;
}

uint32_t pb_borrow_rules(int32_t pid) {
    @autoreleasepool {
        return PBBorrowRules([NSRunningApplication runningApplicationWithProcessIdentifier:pid].bundleIdentifier);
    }
}

/// Whether the pointer now has the shape it takes over selectable text.
uint32_t pb_cursor_is_text(void) {
    @autoreleasepool {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        NSCursor *now = NSCursor.currentSystemCursor;
#pragma clang diagnostic pop
        for (NSCursor *text in @[NSCursor.IBeamCursor, NSCursor.IBeamCursorForVerticalLayout]) {
            if (now && NSEqualSizes(now.image.size, text.image.size) && NSEqualPoints(now.hotSpot, text.hotSpot)) return 1;
        }
        return 0;
    }
}

/// The window under a point: one of PopBar's own at any level, or else the topmost normal
/// window. Uses only what the window list tells every app (no titles, no contents).
uint32_t pb_window_at(double x, double y, int32_t *pid, uint32_t *number, double *bounds) {
    @autoreleasepool {
        CFArrayRef list = CGWindowListCopyWindowInfo(
            kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID);
        NSArray<NSDictionary *> *windows = CFBridgingRelease(list);
        pid_t own = NSProcessInfo.processInfo.processIdentifier;
        for (NSDictionary *window in windows) {
            pid_t owner = [window[(__bridge id)kCGWindowOwnerPID] intValue];
            if (owner != own && [window[(__bridge id)kCGWindowLayer] intValue] != 0) continue;
            if ([window[(__bridge id)kCGWindowAlpha] doubleValue] <= 0.01) continue;
            CGRect rect;
            if (!CGRectMakeWithDictionaryRepresentation(
                    (__bridge CFDictionaryRef)window[(__bridge id)kCGWindowBounds], &rect)) continue;
            if (!CGRectContainsPoint(rect, CGPointMake(x, y))) continue;
            *pid = owner;
            *number = [window[(__bridge id)kCGWindowNumber] unsignedIntValue];
            bounds[0] = rect.origin.x;
            bounds[1] = rect.origin.y;
            bounds[2] = rect.size.width;
            bounds[3] = rect.size.height;
            return 1;
        }
        return 0;
    }
}

static BOOL PBConcealed(NSArray<NSPasteboardType> *types) {
    for (NSPasteboardType type in types) {
        if ([type hasPrefix:@"org.nspasteboard.Concealed"]) return YES;
    }
    return NO;
}

/// Everything on the clipboard, or nil if it could not all be put back.
static NSArray<NSPasteboardItem *> *PBSaveBoard(NSPasteboard *board) {
    NSInteger count = board.changeCount;
    CFAbsoluteTime started = CFAbsoluteTimeGetCurrent();
    NSArray<NSPasteboardItem *> *items = board.pasteboardItems;
    if (!items || (!items.count && board.types.count) || items.count > PBMaxItems) return nil;
    // A password manager clears its copy later; putting it back would keep it. Look at every
    // label before reading anything.
    if (PBConcealed(board.types)) return nil;
    for (NSPasteboardItem *item in items) {
        if (item.types.count > PBMaxTypes || PBConcealed(item.types)) return nil;
        for (NSPasteboardType type in item.types) {
            if ([type containsString:@"promise"]) return nil;
        }
    }
    NSMutableArray<NSPasteboardItem *> *saved = [NSMutableArray array];
    NSUInteger bytes = 0;
    for (NSPasteboardItem *item in items) {
        NSPasteboardItem *copy = [NSPasteboardItem new];
        for (NSPasteboardType type in item.types) {
            NSData *data = [item dataForType:type];
            if (!data) return nil;
            bytes += data.length;
            if (bytes > PBMaxBytes || CFAbsoluteTimeGetCurrent() - started > 0.25) return nil;
            if (![copy setData:data forType:type]) return nil;
        }
        [saved addObject:copy];
    }
    return board.changeCount == count ? saved : nil;
}

/// The new change count, or -1 if the old content could not be written.
static NSInteger PBRestoreBoard(NSPasteboard *board, NSArray<NSPasteboardItem *> *saved) {
    // Build everything first, so that a failure here leaves the clipboard untouched.
    NSMutableArray<NSArray *> *tries = [NSMutableArray array];
    for (int attempt = 0; attempt < 2; ++attempt) {
        NSMutableArray<NSPasteboardItem *> *items = [NSMutableArray array];
        for (NSPasteboardItem *item in saved) {
            NSPasteboardItem *copy = [NSPasteboardItem new];
            for (NSPasteboardType type in item.types) {
                NSData *data = [item dataForType:type];
                if (!data || ![copy setData:data forType:type]) return -1;
            }
            [items addObject:copy];
        }
        [tries addObject:items];
    }
    NSInteger count = 0;
    for (NSArray *items in tries) {
        // Somebody else has written since the failed attempt: leave theirs.
        if (count && board.changeCount != count) return -1;
        // Whether the old content was meant for this Mac only cannot be read, so assume it was.
        count = [board prepareForNewContentsWithOptions:NSPasteboardContentsCurrentHostOnly];
        if (!items.count || [board writeObjects:items]) return board.changeCount;
    }
    return -1;
}

/// The text an app has just copied; nil for files, or for a line copied without a selection.
static NSString *PBCopiedText(NSPasteboard *board, NSInteger count) {
    NSArray<NSPasteboardType> *types = board.types;
    if ([types containsObject:NSPasteboardTypeFileURL]) return nil;
    if (PBConcealed(types)) return nil;
    NSData *web = [board dataForType:@"org.chromium.web-custom-data"];
    NSData *whole = [@"\"isFromEmptySelection\":true" dataUsingEncoding:NSUTF16LittleEndianStringEncoding];
    if (web && [web rangeOfData:whole options:0 range:NSMakeRange(0, web.length)].location != NSNotFound) return nil;
    // Reading that can take a moment, and something else may be there by now.
    if (board.changeCount != count) return nil;
    return [board stringForType:NSPasteboardTypeString];
}

/// NULL when the clipboard cannot be borrowed safely.
void *pb_borrow_begin(void) {
    @autoreleasepool {
        NSPasteboard *board = PB_BOARD;
        if (@available(macOS 15.4, *)) {
            // Anything but a standing permission would show a question on every selection.
            NSInteger access = [[board valueForKey:@"accessBehavior"] integerValue];
            if (access == 1 || access == 3) return NULL;
        }
        NSArray *saved = PBSaveBoard(board);
        return saved ? (void *)CFBridgingRetain(saved) : NULL;
    }
}

void pb_borrow_press_copy(int32_t pid) {
    CGEventSourceRef source = CGEventSourceCreate(kCGEventSourceStatePrivate);
    for (int down = 1; down >= 0; --down) {
        CGEventRef key = CGEventCreateKeyboardEvent(source, 8, down != 0);
        if (!key) continue;
        CGEventSetFlags(key, kCGEventFlagMaskCommand);
        CGEventPostToPid(pid, key);
        CFRelease(key);
    }
    if (source) CFRelease(source);
}

/// Only what is held on the keyboard, not the Command-C sent above.
uint32_t pb_modifiers_down(void) {
    CGEventFlags flags = CGEventSourceFlagsState(kCGEventSourceStateHIDSystemState);
    return (flags & (kCGEventFlagMaskCommand | kCGEventFlagMaskControl | kCGEventFlagMaskAlternate)) != 0;
}

/// Take the copied text (UTF-8, freed with pb_borrow_free), then put the clipboard back if
/// nobody has written to it since `copied`. `restored` receives the resulting change count, or
/// -1 if the clipboard was left alone.
char *pb_borrow_end(void *handle, int64_t before, int64_t copied, int64_t *restored) {
    @autoreleasepool {
        NSArray<NSPasteboardItem *> *saved = CFBridgingRelease(handle);
        NSPasteboard *board = PB_BOARD;
        *restored = -1;
        if (copied == before || board.changeCount != copied) return NULL;
        NSString *text = PBCopiedText(board, copied);
        if (board.changeCount != copied) return NULL;
        *restored = PBRestoreBoard(board, saved);
        const char *utf8 = text.UTF8String;
        return utf8 && strlen(utf8) == [text lengthOfBytesUsingEncoding:NSUTF8StringEncoding] ? strdup(utf8) : NULL;
    }
}

/// Whether the keys of a copy or cut (with Command, or Control in a remote desktop) are held
/// down on the keyboard.
uint32_t pb_copy_keys_down(void) {
    CGEventSourceStateID state = kCGEventSourceStateHIDSystemState;
    CGEventFlags flags = CGEventSourceFlagsState(state);
    return (CGEventSourceKeyState(state, 8) || CGEventSourceKeyState(state, 7)) && (flags & (kCGEventFlagMaskCommand | kCGEventFlagMaskControl)) != 0;
}

void pb_borrow_free(char *text) { free(text); }
