#import "bar_lens.h"
#import <QuartzCore/QuartzCore.h>
#include <math.h>
#include "glass.h"

static const CGFloat PBLensScale = 1.5;
static const CGFloat PBLensMarginX = 90, PBLensMarginY = 46;

double pb_lens_weight(double slots) {
    const double reach = 1.9;
    double d = fabs(slots) / reach;
    if (!(d < 1)) return 0;
    double c = cos(M_PI_2 * d);
    return c * c;
}

@implementation PBLensIcon
@end

@implementation PBLens {
    NSArray<PBLensIcon *> *_icons;
    NSMutableArray<CALayer *> *_glyphs;
    CALayer *_tile, *_plate;
    CATextLayer *_name;
    NSSize _bar;
    BOOL _down, _pressed, _quiet, _nameFits;
    CGFloat _radius, _slot, _peak, _nameSize;
    NSColor *_ink, *_inkOnTile, *_tileColor, *_plateColor, *_rim;
    NSTimer *_timer;
    CFTimeInterval _last;
    NSInteger _index;
    CGFloat _aimX, _x, _presence, _tileX, _tileV, _press, _nameAlpha;
}

static NSColor *PBOpaque(NSColor *color, NSColor *over) {
    NSColor *base = [over colorWithAlphaComponent:1];
    return [base blendedColorWithFraction:color.alphaComponent ofColor:[color colorWithAlphaComponent:1]] ?: base;
}

- (instancetype)initWithIcons:(NSArray<PBLensIcon *> *)icons style:(const PBStyle *)style barSize:(NSSize)size {
    if (!(self = [super init])) return nil;
    _icons = [icons copy];
    _bar = size;
    _down = style->popup_under != 0;
    _radius = MAX(3, style->radius - 3);
    _rise = round(size.height * 0.25);
    _slot = icons.count ? size.width / icons.count : size.width;
    // Crowded slots leave less room to grow before neighbours touch.
    CGFloat side = icons.count ? NSWidth(icons.firstObject.rest) : 1;
    _peak = MAX(1, MIN(PBLensScale, _slot * 0.92 / MAX(1, side)));
    _nameSize = MAX(10, MIN(12, style->font_size - 1));
    NSColor *background = PBColor(style->background);
    _ink = PBColor(style->foreground);
    _inkOnTile = PBColor(style->highlight_text);
    _tileColor = PBOpaque(PBColor(style->highlight), background);
    _plateColor = [background colorWithAlphaComponent:0.96];
    _rim = PBColor(style->border);
    _index = -1;
    return self;
}

- (void)dealloc { [self stop]; }

- (BOOL)moving { return _timer != nil; }

- (void)build:(NSWindow *)bar {
    NSRect frame = NSInsetRect(bar.frame, -PBLensMarginX, -PBLensMarginY);
    _window = [[NSPanel alloc] initWithContentRect:frame
        styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
          backing:NSBackingStoreBuffered defer:NO];
    _window.releasedWhenClosed = NO;
    _window.opaque = NO;
    _window.backgroundColor = NSColor.clearColor;
    _window.hasShadow = NO;
    _window.ignoresMouseEvents = YES;
    _window.hidesOnDeactivate = NO;
    // One level up: a click brings the bar to the front of its own level, and it would cover
    // the icons.
    _window.level = bar.level + 1;
    _window.collectionBehavior = bar.collectionBehavior;
    _window.animationBehavior = NSWindowAnimationBehaviorNone;
    [_window setAccessibilityElement:NO];
    NSView *view = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, NSWidth(frame), NSHeight(frame))];
    view.wantsLayer = YES;
    _window.contentView = view;
    CGFloat scale = MAX(1, bar.backingScaleFactor);

    _tile = [CALayer layer];
    _tile.name = @"popbar.lensTile";
    _tile.backgroundColor = _tileColor.CGColor;
    _tile.cornerRadius = _radius;
    _tile.cornerCurve = kCACornerCurveContinuous;
    _tile.borderWidth = 1 / scale;
    _tile.borderColor = _rim.CGColor;
    _tile.shadowColor = NSColor.blackColor.CGColor;
    _tile.shadowRadius = 5;
    _tile.shadowOffset = CGSizeMake(0, -2);
    [view.layer addSublayer:_tile];

    _glyphs = [NSMutableArray arrayWithCapacity:_icons.count];
    for (PBLensIcon *icon in _icons) {
        CGFloat side = NSWidth(icon.rest);
        CALayer *glyph = [CALayer layer], *mask = [CALayer layer];
        glyph.bounds = mask.frame = CGRectMake(0, 0, side, side);
        glyph.backgroundColor = _ink.CGColor;
        // Drawn at full size, so it is sharpest when it is largest.
        NSImage *image = PBSymbol(icon.symbol, side * _peak);
        NSRect whole = NSMakeRect(0, 0, side * _peak, side * _peak);
        NSBitmapImageRep *pixels = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
            pixelsWide:(NSInteger)ceil(NSWidth(whole) * scale) pixelsHigh:(NSInteger)ceil(NSHeight(whole) * scale)
            bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
            colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
        pixels.size = whole.size;
        NSGraphicsContext *context = [NSGraphicsContext graphicsContextWithBitmapImageRep:pixels];
        if (context) {
            [NSGraphicsContext saveGraphicsState];
            NSGraphicsContext.currentContext = context;
            [image drawInRect:whole];
            [NSGraphicsContext restoreGraphicsState];
        }
        mask.contents = (__bridge id)pixels.CGImage;
        mask.minificationFilter = kCAFilterTrilinear;
        glyph.mask = mask;
        [view.layer addSublayer:glyph];
        [_glyphs addObject:glyph];
    }

    _plate = [CALayer layer];
    _plate.name = @"popbar.lensName";
    _plate.backgroundColor = _plateColor.CGColor;
    _plate.cornerCurve = kCACornerCurveContinuous;
    _plate.borderWidth = 1 / scale;
    _plate.borderColor = _rim.CGColor;
    _plate.shadowColor = NSColor.blackColor.CGColor;
    _plate.shadowRadius = 5;
    _plate.shadowOpacity = 0.22;
    _plate.shadowOffset = CGSizeMake(0, -1);
    _name = [CATextLayer layer];
    _name.font = (__bridge CFTypeRef)[NSFont systemFontOfSize:_nameSize weight:NSFontWeightMedium];
    _name.fontSize = _nameSize;
    _name.foregroundColor = _ink.CGColor;
    _name.alignmentMode = kCAAlignmentCenter;
    _name.contentsScale = scale;
    [_plate addSublayer:_name];
    [view.layer addSublayer:_plate];

    // At the very edge of the screen there is no room for the name.
    CGFloat height = [self nameHeight];
    NSRect screen = bar.screen ? bar.screen.frame : NSMakeRect(-1e6, -1e6, 2e6, 2e6);
    _nameFits = _down ? NSMinY(bar.frame) - _rise - 5 - height >= NSMinY(screen)
                      : NSMaxY(bar.frame) + _rise + 5 + height <= NSMaxY(screen);
}

- (CGFloat)nameHeight { return ceil(_nameSize * 1.3) + 6; }

- (void)pointAt:(CGFloat)x index:(NSInteger)index pressed:(BOOL)pressed quiet:(BOOL)quiet over:(NSWindow *)bar {
    if (index >= (NSInteger)_icons.count) index = -1;
    if (index < 0 && !_active) return;
    if (!_active) {
        _active = YES;
        _presence = _tileV = _press = _nameAlpha = 0;
        _x = x;
        _tileX = NSMidX(_icons[index].slot);
        [self build:bar];
        [self place];
        [_window orderFrontRegardless];
        if (_onActive) _onActive(YES);
    }
    if (index >= 0) {
        _aimX = x;
        // Back after it has all but gone: start here instead of gliding over from before.
        if (_presence < 0.05) { _x = x; _tileX = NSMidX(_icons[index].slot); _tileV = 0; }
        if (index != _index || !_name.string) [self setName:_icons[index].title];
    }
    _index = index;
    _pressed = pressed;
    _quiet = quiet;
    if (_timer) return;
    _last = CACurrentMediaTime();
    __weak PBLens *weak = self;
    _timer = [NSTimer timerWithTimeInterval:1.0 / 120 repeats:YES block:^(NSTimer *timer) {
        PBLens *lens = weak;
        if (!lens) { [timer invalidate]; return; }
        CFTimeInterval now = CACurrentMediaTime(), passed = now - lens->_last;
        lens->_last = now;
        [lens step:passed];
    }];
    [NSRunLoop.mainRunLoop addTimer:_timer forMode:NSRunLoopCommonModes];
}

- (void)setName:(NSString *)title {
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    NSFont *font = [NSFont systemFontOfSize:_nameSize weight:NSFontWeightMedium];
    CGFloat width = MIN(170, ceil([title sizeWithAttributes:@{NSFontAttributeName: font}].width) + 1);
    CGFloat height = [self nameHeight];
    _name.string = title;
    _name.truncationMode = kCATruncationEnd;
    _plate.bounds = CGRectMake(0, 0, width + 14, height);
    _plate.cornerRadius = height / 2;
    CGFloat line = ceil(font.ascender - font.descender);
    _name.frame = CGRectMake(7, (height - line) / 2, width, line);
    [CATransaction commit];
}

- (void)step:(CFTimeInterval)seconds {
    if (!_active) return;
    CGFloat dt = MAX(0.001, MIN(0.04, seconds));
    BOOL on = _index >= 0;
    CGFloat goal = on ? 1 : 0;
    _presence += (goal - _presence) * (1 - exp(-dt / (on ? 0.050 : 0.060)));
    _x += (_aimX - _x) * (1 - exp(-dt / 0.024));
    _press += ((_pressed ? 1 : 0) - _press) * (1 - exp(-dt / 0.030));
    CGFloat nameGoal = on && !_quiet && _nameFits ? 1 : 0;
    _nameAlpha += (nameGoal - _nameAlpha) * (1 - exp(-dt / (nameGoal > 0 ? 0.060 : 0.035)));
    CGFloat home = on ? NSMidX(_icons[_index].slot) : _tileX;
    if (!on) _tileV = 0;
    // A light spring with a trace of overshoot, in steps small enough to stay stable.
    for (int i = 0; i < 8; ++i) {
        CGFloat h = dt / 8;
        _tileV += (620 * (home - _tileX) - 38 * _tileV) * h;
        _tileX += _tileV * h;
    }
    BOOL still = fabs(goal - _presence) < 0.004 && (!on || fabs(_aimX - _x) < 0.05) &&
        fabs(home - _tileX) < 0.05 && fabs(_tileV) < 1 && fabs((_pressed ? 1 : 0) - _press) < 0.01 &&
        fabs(nameGoal - _nameAlpha) < 0.01;
    if (still) {
        _presence = goal; _x = on ? _aimX : _x; _tileX = home; _tileV = 0;
        _press = _pressed ? 1 : 0; _nameAlpha = nameGoal;
        if (!on) { [self stop]; return; }
        [_timer invalidate];
        _timer = nil;
    }
    [self place];
}

- (CGFloat)weightOfIcon:(NSUInteger)index {
    return _presence * pb_lens_weight((_x - NSMidX(_icons[index].slot)) / MAX(1, _slot));
}

- (CGFloat)scaleOfIcon:(NSUInteger)index {
    if (!_active || index >= _icons.count) return 1;
    CGFloat scale = 1 + (_peak - 1) * [self weightOfIcon:index];
    return (NSInteger)index == _index ? scale * (1 - 0.08 * _press) : scale;
}

- (void)place {
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    CGFloat outward = _down ? -1 : 1;
    for (NSUInteger i = 0; i < _icons.count; ++i) {
        CALayer *glyph = _glyphs[i];
        NSRect rest = _icons[i].rest;
        CGFloat scale = [self scaleOfIcon:i];
        glyph.position = CGPointMake(PBLensMarginX + NSMidX(rest),
            PBLensMarginY + NSMidY(rest) + outward * _rise * 0.5 * [self weightOfIcon:i]);
        glyph.transform = CATransform3DMakeScale(scale, scale, 1);
        glyph.backgroundColor = ((NSInteger)i == _index ? _inkOnTile : _ink).CGColor;
    }
    NSUInteger under = 0;
    for (NSUInteger i = 0; i < _icons.count; ++i)
        if (fabs(NSMidX(_icons[i].slot) - _tileX) < fabs(NSMidX(_icons[under].slot) - _tileX)) under = i;
    CGFloat weight = _presence * (_index >= 0 ? [self weightOfIcon:(NSUInteger)_index] : [self weightOfIcon:under]);
    CGFloat slot = NSWidth(_icons[under].slot);
    CGFloat width = MAX(4, (slot - MIN(5, slot / 2)) * (1 + 0.12 * weight)) * (1 - 0.05 * _press);
    CGFloat height = _bar.height - 6 + _rise * weight * (1 - 0.35 * _press);
    CGFloat base = _down ? _bar.height - 3 - height : 3;
    _tile.frame = CGRectMake(PBLensMarginX + _tileX - width / 2, PBLensMarginY + base, width, height);
    _tile.opacity = MIN(1, _presence * 1.6);
    _tile.shadowOpacity = 0.26 * weight;
    CGPathRef shape = CGPathCreateWithRoundedRect(_tile.bounds, MIN(_radius, width / 2), MIN(_radius, height / 2), NULL);
    _tile.shadowPath = shape;
    CGPathRelease(shape);
    CGFloat away = 5 + _plate.bounds.size.height / 2 - 4 * (1 - _nameAlpha);
    CGFloat edge = _down ? -_rise - away : _bar.height + _rise + away;
    CGFloat px = MAX(1, _window.backingScaleFactor);
    _plate.position = CGPointMake(round((PBLensMarginX + _tileX) * px) / px, round((PBLensMarginY + edge) * px) / px);
    _plate.opacity = _nameAlpha * _presence;
    [CATransaction commit];
}

- (void)stop {
    [_timer invalidate];
    _timer = nil;
    _index = -1;
    if (!_active) return;
    _active = NO;
    if (_onActive) _onActive(NO);
    [_window orderOut:nil];
    _window = nil;
    _glyphs = nil;
}
@end
