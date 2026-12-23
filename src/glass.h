#pragma once
#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#include <math.h>

// Small drawing helpers shared by the floating bar and the result panel.

static inline NSColor *PBColor(uint32_t rgba) {
    return [NSColor colorWithSRGBRed:((rgba >> 24) & 255) / 255.0
                              green:((rgba >> 16) & 255) / 255.0
                               blue:((rgba >> 8) & 255) / 255.0
                              alpha:(rgba & 255) / 255.0];
}

static inline NSString *PBString(const char *s) {
    return s ? ([NSString stringWithUTF8String:s] ?: @"") : @"";
}

static inline NSBezierPath *PBRoundedRect(NSRect rect, CGFloat radius) {
    CGFloat r = MAX(0, MIN(radius, MIN(NSWidth(rect), NSHeight(rect)) / 2));
    return [NSBezierPath bezierPathWithRoundedRect:rect xRadius:r yRadius:r];
}

static inline BOOL PBReduceMotion(void) {
    return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;
}

static inline NSImage *PBRoundedMaskImage(NSSize size, CGFloat radius) {
    if (size.width <= 0 || size.height <= 0) return nil;
    NSImage *mask = [NSImage imageWithSize:size flipped:NO
        drawingHandler:^BOOL(NSRect bounds) {
            [NSColor.clearColor setFill];
            NSRectFill(bounds);
            [NSColor.blackColor setFill];
            [PBRoundedRect(bounds, radius) fill];
            return YES;
        }];
    mask.cacheMode = NSImageCacheNever;
    return mask;
}

// The same shape for glass that changes its size: only the corners are drawn, once.
static inline NSImage *PBStretchingMaskImage(CGFloat radius) {
    CGFloat r = MAX(1, ceil(radius)), side = 2 * r + 1;
    NSImage *mask = [NSImage imageWithSize:NSMakeSize(side, side) flipped:NO
        drawingHandler:^BOOL(NSRect bounds) {
            [NSColor.blackColor setFill];
            [PBRoundedRect(bounds, radius) fill];
            return YES;
        }];
    mask.capInsets = NSEdgeInsetsMake(r, r, r, r);
    mask.resizingMode = NSImageResizingModeStretch;
    return mask;
}

// Configure SF Symbols at their on-screen point size, not at the resolution of
// an intermediate image. Broad, sparse symbols and dense stacked documents
// need different optical sizes to look equally weighted in the same slot.
static inline NSImage *PBSymbol(NSString *name, CGFloat points) {
    if (!name.length || !isfinite(points) || points <= 0) return nil;
    // The small standalone AppKit host has no Rust renderer. Keep the native
    // symbol path for it and for extension glyphs outside our nine marks.
    extern uint32_t pb_action_glyph_rgba(const char *, uint8_t *, size_t) __attribute__((weak_import));
    if (pb_action_glyph_rgba && points >= 4 && points <= 64) {
        static NSCache<NSString *, NSImage *> *cache;
        static dispatch_once_t once;
        dispatch_once(&once, ^{ cache = [[NSCache alloc] init]; cache.countLimit = 96; });
        NSString *key = [NSString stringWithFormat:@"%@-%g", name, (double)points];
        NSImage *cached = [cache objectForKey:key];
        if (cached) return cached;
        NSInteger side = (NSInteger)ceil(points * 2);
        NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
            pixelsWide:side pixelsHigh:side bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES
            isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bitmapFormat:NSBitmapFormatAlphaNonpremultiplied
            bytesPerRow:side*4 bitsPerPixel:32];
        if (rep.bitmapData && pb_action_glyph_rgba(name.UTF8String, rep.bitmapData, (size_t)side)) {
            rep.size = NSMakeSize(points, points);
            NSImage *mark = [[NSImage alloc] initWithSize:rep.size];
            [mark addRepresentation:rep]; mark.template = YES;
            [cache setObject:mark forKey:key];
            return mark;
        }
    }
    NSImage *image = [NSImage imageWithSystemSymbolName:name accessibilityDescription:nil];
    if (!image) image = [NSImage imageWithSystemSymbolName:@"ellipsis.circle" accessibilityDescription:nil];
    CGFloat extent = 0.88;
    NSFontWeight weight = NSFontWeightMedium;
    if ([name isEqualToString:@"textformat.abc"]) {
        extent = 0.97;
        weight = NSFontWeightSemibold;
    } else if ([name isEqualToString:@"scissors"] || [name isEqualToString:@"puzzlepiece"]) {
        extent = 0.93;
    } else if ([name isEqualToString:@"envelope"]) {
        extent = 0.91;
        weight = NSFontWeightRegular;
    } else if ([name isEqualToString:@"doc.on.clipboard"]) {
        extent = 0.83;
        weight = NSFontWeightRegular;
    } else if ([name isEqualToString:@"doc.on.doc"]) {
        weight = NSFontWeightRegular;
    } else if ([name isEqualToString:@"link"]) {
        weight = NSFontWeightSemibold;
    }
    NSImageSymbolConfiguration *style = [NSImageSymbolConfiguration
        configurationWithPointSize:MAX(1, points * 0.78) weight:weight scale:NSImageSymbolScaleMedium];
    NSImage *symbol = [image imageWithSymbolConfiguration:style] ?: image;
    NSSize size = symbol.size;
    if (size.width <= 0 || size.height <= 0) return nil;
    NSImage *canvas = [NSImage imageWithSize:NSMakeSize(points, points) flipped:NO
        drawingHandler:^BOOL(NSRect bounds) {
            CGFloat scale = extent * MIN(NSWidth(bounds) / size.width, NSHeight(bounds) / size.height);
            NSSize fit = NSMakeSize(size.width * scale, size.height * scale);
            NSRect target = NSMakeRect(NSMidX(bounds) - fit.width / 2, NSMidY(bounds) - fit.height / 2,
                                       fit.width, fit.height);
            CGContextRef cg = NSGraphicsContext.currentContext.CGContext;
            CGPoint origin = CGContextConvertPointToDeviceSpace(cg, target.origin);
            origin.x = round(origin.x);
            origin.y = round(origin.y);
            target.origin = CGContextConvertPointToUserSpace(cg, origin);
            [symbol drawInRect:target];
            return YES;
        }];
    canvas.cacheMode = NSImageCacheNever;
    canvas.template = YES;
    return canvas;
}

// Keep AppKit's backing-layer anchor and layout untouched: apply `change` around the
// layer's centre rather than around a possibly off-centre anchor.
static inline CATransform3D PBAboutCenter(CALayer *layer, CATransform3D change) {
    CGFloat dx = (0.5 - layer.anchorPoint.x) * CGRectGetWidth(layer.bounds);
    CGFloat dy = (0.5 - layer.anchorPoint.y) * CGRectGetHeight(layer.bounds);
    CATransform3D pose = CATransform3DConcat(CATransform3DMakeTranslation(-dx, -dy, 0), change);
    return CATransform3DConcat(pose, CATransform3DMakeTranslation(dx, dy, 0));
}

static inline CATransform3D PBCenteredScaleTransform(CALayer *layer, CGFloat lift, CGFloat scale) {
    CATransform3D pose = CATransform3DMakeScale(scale, scale, 1);
    if (scale != 1 && layer) pose = PBAboutCenter(layer, pose);
    if (lift != 0 && layer.superlayer) {
        pose.m42 += layer.superlayer.contentsAreFlipped ? -lift : lift;
    }
    return pose;
}

// One piece of content arriving a moment after its neighbour. The move is additive, so
// a hover pose on the same layer keeps working while it lands.
static inline void PBArrive(CALayer *layer, CGFloat dx, CGFloat dy, CFTimeInterval delay) {
    if (!layer || PBReduceMotion()) return;
    CFTimeInterval begin = [layer convertTime:CACurrentMediaTime() fromLayer:nil] + delay;
    CABasicAnimation *fade = [CABasicAnimation animationWithKeyPath:@"opacity"];
    fade.fromValue = @0;
    fade.toValue = @(layer.opacity);
    fade.duration = 0.14;
    fade.beginTime = begin;
    fade.fillMode = kCAFillModeBackwards;
    fade.timingFunction = [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
    [layer addAnimation:fade forKey:@"popbar.arriveFade"];
    CASpringAnimation *move = [CASpringAnimation animationWithKeyPath:@"transform.translation"];
    move.fromValue = [NSValue valueWithSize:NSMakeSize(dx, dy)];
    move.toValue = [NSValue valueWithSize:NSZeroSize];
    move.additive = YES;
    move.stiffness = 420;
    move.damping = 27;
    move.duration = move.settlingDuration;
    move.beginTime = begin;
    move.fillMode = kCAFillModeBackwards;
    [layer addAnimation:move forKey:@"popbar.arriveMove"];
}

// A tick that draws itself, centred in `box`.
static inline CAShapeLayer *PBCheck(CGRect box, BOOL flipped, NSColor *color, CGFloat scale,
                                    CFTimeInterval delay) {
    CAShapeLayer *check = [CAShapeLayer layer];
    CGFloat side = MIN(box.size.width, box.size.height);
    CGFloat x = CGRectGetMidX(box) - side / 2, y = CGRectGetMidY(box) - side / 2;
    CGMutablePathRef path = CGPathCreateMutable();
    const CGFloat points[][2] = {{0.18, 0.50}, {0.41, 0.26}, {0.83, 0.75}};
    for (int i = 0; i < 3; ++i) {
        CGFloat up = flipped ? 1 - points[i][1] : points[i][1];
        if (i == 0) CGPathMoveToPoint(path, NULL, x + side * points[i][0], y + side * up);
        else CGPathAddLineToPoint(path, NULL, x + side * points[i][0], y + side * up);
    }
    check.path = path;
    CGPathRelease(path);
    check.fillColor = nil;
    check.strokeColor = color.CGColor;
    check.lineWidth = MAX(1.4, side * 0.13);
    check.lineCap = kCALineCapRound;
    check.lineJoin = kCALineJoinRound;
    check.contentsScale = scale;
    if (!PBReduceMotion()) {
        CABasicAnimation *draw = [CABasicAnimation animationWithKeyPath:@"strokeEnd"];
        draw.fromValue = @0;
        draw.toValue = @1;
        draw.duration = 0.26;
        draw.beginTime = CACurrentMediaTime() + delay;
        draw.fillMode = kCAFillModeBackwards;
        draw.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.3 :0 :0.2 :1];
        [check addAnimation:draw forKey:@"popbar.check"];
    }
    return check;
}
