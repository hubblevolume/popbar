// The clipboard comes back exactly as it was. Uses its own pasteboard, never the real one.
#import <AppKit/AppKit.h>
static NSPasteboard *PBTestBoard(void);
#define PB_BOARD PBTestBoard()
#include "../src/borrow.m"

static NSPasteboard *PBTestBoard(void) {
    static NSPasteboard *board;
    if (!board) board = [NSPasteboard pasteboardWithUniqueName];
    return board;
}

#define CHECK(...) do { if (!(__VA_ARGS__)) { fprintf(stderr, "borrow_smoke:%d: %s\n", __LINE__, #__VA_ARGS__); return 1; } } while (0)

int main(void) {
    @autoreleasepool {
        NSPasteboard *board = PBTestBoard();
        NSData *rich = [@"{\\rtf1 old}" dataUsingEncoding:NSUTF8StringEncoding];
        NSPasteboardItem *first = [NSPasteboardItem new], *second = [NSPasteboardItem new];
        [first setString:@"旧内容 🍎" forType:NSPasteboardTypeString];
        [first setData:rich forType:NSPasteboardTypeRTF];
        [second setString:@"second" forType:NSPasteboardTypeString];
        [board clearContents];
        CHECK([board writeObjects:@[first, second]]);

        // An ordinary copy is read and the old items return, all types included.
        int64_t before = board.changeCount, restored = 0;
        void *saved = pb_borrow_begin();
        CHECK(saved);
        [board clearContents];
        [board setString:@"选中的字" forType:NSPasteboardTypeString];
        char *text = pb_borrow_end(saved, before, board.changeCount, &restored);
        CHECK(text && strcmp(text, "选中的字") == 0);
        pb_borrow_free(text);
        CHECK(restored == board.changeCount && board.pasteboardItems.count == 2);
        CHECK([[board.pasteboardItems[0] stringForType:NSPasteboardTypeString] isEqualToString:@"旧内容 🍎"]);
        CHECK([[board.pasteboardItems[0] dataForType:NSPasteboardTypeRTF] isEqualToData:rich]);

        // Nothing copied: nothing touched.
        before = board.changeCount;
        CHECK(!pb_borrow_end(pb_borrow_begin(), before, before, &restored) && board.changeCount == before);

        // Somebody else wrote in between: theirs stays.
        saved = pb_borrow_begin();
        [board clearContents];
        int64_t copied = board.changeCount;
        [board clearContents];
        [board setString:@"newer" forType:NSPasteboardTypeString];
        CHECK(!pb_borrow_end(saved, before, copied, &restored));
        CHECK([[board stringForType:NSPasteboardTypeString] isEqualToString:@"newer"]);

        // A password on the clipboard is left alone.
        [board clearContents];
        [board setString:@"x" forType:NSPasteboardTypeString];
        [board setString:@"" forType:@"org.nspasteboard.ConcealedType"];
        CHECK(!pb_borrow_begin());
        [board releaseGlobally];
        puts("borrow ok");
        return 0;
    }
}
